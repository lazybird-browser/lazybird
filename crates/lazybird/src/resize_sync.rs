//! On macOS, a resize commits the window's new size before the page has a frame of that size. Then the window shows a
//! page laid out for the old size, or white where the page has not grown yet. So the commit must wait for the page.
//!
//! Before a pane of the page area tells its tab its new size, Ladybird's Compositor starts to hold the changes to the
//! page's layer. Before the window's CoreAnimation transaction commits, the shell waits for a frame at the new size.
//! After the commit, the Compositor releases its changes. So the window server shows the window and the page together.
//! Ladybird's own macOS window uses the same method.
//!
//! The commit waits for one display frame at most, for all the panes that resized together, such as both panes of a
//! split whose divider moves. A longer wait would let the window resize only as fast as the page lays out. When the pages
//! miss several of those frames in a row, the commit does not wait for them again until the resize pauses. Until then,
//! the pages lag behind the window, as they do without the wait. One late frame says little about the page: the first
//! frame of a resize is often late, as nothing was drawing before it.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use ladybird_sys as sys;
use objc2::{class, msg_send, runtime::Bool, sel};

use crate::engine::{DeviceSize, Pane, WindowId};

/// One frame of a 60 Hz display.
const FRAME_WAIT: Duration = Duration::from_millis(17);
/// After the commit, the shell waits this long at most for the Compositor to release its changes.
const RELEASE_WAIT: Duration = Duration::from_millis(50);
/// A resize ends after this long without a new size. Then the commit waits again for a page that lagged.
const RESIZE_PAUSE: Duration = Duration::from_millis(67);

/// After this many resizes in a row whose frames came late, the commit stops waiting.
const MISSES_THAT_END_THE_WAITING: u32 = 3;

/// The numbers that `+[CATransaction addCommitHandler:forPhase:]` uses for the phases of a transaction.
const PHASE_PRE_COMMIT: i32 = 1;
const PHASE_POST_COMMIT: i32 = 2;

#[derive(Clone, Copy)]
struct HeldPane {
    pane: Pane,
    token: u64,
    size: DeviceSize,
}

/// Whether the pages keep up with the resize, so that the commit still waits for them.
#[derive(Default)]
struct Pace {
    last_resize: Option<Instant>,
    misses_in_a_row: u32,
}

impl Pace {
    fn resize_starts(&mut self, now: Instant) {
        if self
            .last_resize
            .is_none_or(|last| now.duration_since(last) >= RESIZE_PAUSE)
        {
            self.misses_in_a_row = 0;
        }
        self.last_resize = Some(now);
    }

    fn frames_awaited(&mut self, arrived: bool) {
        self.misses_in_a_row = if arrived { 0 } else { self.misses_in_a_row + 1 };
    }

    /// The waits of a resize can take longer than a pause, and must not count as one.
    fn resize_ended(&mut self, now: Instant) {
        self.last_resize = Some(now);
    }

    fn keeps_up(&self) -> bool {
        self.misses_in_a_row < MISSES_THAT_END_THE_WAITING
    }
}

#[derive(Default)]
struct State {
    /// The panes whose frames the Compositor holds until the open transaction commits.
    held: Vec<HeldPane>,
    pace: Pace,
}

pub struct ResizeSync {
    window: WindowId,
    state: RefCell<State>,
}

fn raw_pane(pane: Pane) -> u32 {
    match pane {
        Pane::Main => sys::LB_PANE_MAIN,
        Pane::Split => sys::LB_PANE_SPLIT,
    }
}

/// What is left of the wait, in the milliseconds that the bridge takes.
fn milliseconds_until(deadline: Instant) -> u32 {
    deadline
        .saturating_duration_since(Instant::now())
        .as_millis() as u32
}

impl ResizeSync {
    pub fn new(window: WindowId) -> Rc<Self> {
        Rc::new(Self {
            window,
            state: RefCell::default(),
        })
    }

    /// Call this before the pane tells its tab the new size. Call it while GPUI paints the window, in the transaction
    /// that commits the window's new size.
    pub fn will_resize(self: &Rc<Self>, pane: Pane, size: DeviceSize) {
        let first_in_transaction = {
            let mut state = self.state.borrow_mut();
            if state.held.iter().any(|held| held.pane == pane) {
                return;
            }
            let first_in_transaction = state.held.is_empty();
            if first_in_transaction {
                state.pace.resize_starts(Instant::now());
                if !state.pace.keeps_up() {
                    return;
                }
            }
            first_in_transaction
        };

        if first_in_transaction {
            // SAFETY: `respondsToSelector:` has no requirements on its caller.
            let can_hook_commit: Bool = unsafe {
                msg_send![
                    class!(CATransaction),
                    respondsToSelector: sel!(addCommitHandler:forPhase:)
                ]
            };
            if !can_hook_commit.as_bool() {
                log::debug!(
                    "CoreAnimation has no commit handlers, so the page is not resized with the window"
                );
                return;
            }
        }

        let token = sys::lb_window_begin_synchronized_resize(self.window, raw_pane(pane));
        log::trace!("Resizing the {pane:?} pane with the window to {size:?}");
        self.state
            .borrow_mut()
            .held
            .push(HeldPane { pane, token, size });
        if !first_in_transaction {
            return;
        }

        let this = self.clone();
        let before_commit = block2::RcBlock::new(move || this.await_frames());
        let this = self.clone();
        let after_commit = block2::RcBlock::new(move || this.release());
        // SAFETY: CoreAnimation copies the handlers. It runs them on this thread, in the transaction that is open while
        // the window paints.
        unsafe {
            let _: Bool = msg_send![
                class!(CATransaction),
                addCommitHandler: &*before_commit,
                forPhase: PHASE_PRE_COMMIT
            ];
            let _: Bool = msg_send![
                class!(CATransaction),
                addCommitHandler: &*after_commit,
                forPhase: PHASE_POST_COMMIT
            ];
        }
    }

    fn await_frames(&self) {
        let held = self.state.borrow().held.clone();
        let deadline = Instant::now() + FRAME_WAIT;
        let mut all_arrived = true;
        for HeldPane { pane, token, size } in held {
            let arrived = sys::lb_window_await_synchronized_resize_frame(
                self.window,
                raw_pane(pane),
                token,
                size.width,
                size.height,
                milliseconds_until(deadline),
            );
            log::trace!(
                "The {pane:?} pane's frame at {size:?} came in time for the window's: {arrived}"
            );
            all_arrived &= arrived;
        }
        self.state.borrow_mut().pace.frames_awaited(all_arrived);
    }

    fn release(&self) {
        log::trace!("The window committed its new size");
        let held = std::mem::take(&mut self.state.borrow_mut().held);
        let deadline = Instant::now() + RELEASE_WAIT;
        for HeldPane { pane, token, .. } in held {
            sys::lb_window_commit_synchronized_resize(
                self.window,
                raw_pane(pane),
                token,
                milliseconds_until(deadline),
            );
        }
        self.state.borrow_mut().pace.resize_ended(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    /// Resizes a frame after the last resize, and says whether the commit waited for the page.
    fn resize(pace: &mut Pace, now: &mut Instant, arrives: bool) -> bool {
        *now += FRAME;
        pace.resize_starts(*now);
        let waits = pace.keeps_up();
        if waits {
            pace.frames_awaited(arrives);
            pace.resize_ended(*now);
        }
        waits
    }

    #[test]
    fn a_late_frame_does_not_end_the_waiting() {
        let (mut pace, mut now) = (Pace::default(), Instant::now());
        for arrives in [false, false, true, false, false, true] {
            assert!(resize(&mut pace, &mut now, arrives));
        }
        assert!(resize(&mut pace, &mut now, true));
    }

    #[test]
    fn a_slow_page_is_not_waited_for_until_the_resize_pauses() {
        let (mut pace, mut now) = (Pace::default(), Instant::now());
        for _ in 0..MISSES_THAT_END_THE_WAITING {
            assert!(resize(&mut pace, &mut now, false));
        }
        assert!(!resize(&mut pace, &mut now, false));
        assert!(!resize(&mut pace, &mut now, false));
        now += RESIZE_PAUSE;
        assert!(resize(&mut pace, &mut now, true));
    }

    #[test]
    fn a_long_wait_is_not_a_pause() {
        let (mut pace, mut now) = (Pace::default(), Instant::now());
        for _ in 0..MISSES_THAT_END_THE_WAITING {
            now += FRAME;
            pace.resize_starts(now);
            assert!(pace.keeps_up());
            pace.frames_awaited(false);
            now += RESIZE_PAUSE;
            pace.resize_ended(now);
        }
        assert!(!resize(&mut pace, &mut now, true));
    }
}
