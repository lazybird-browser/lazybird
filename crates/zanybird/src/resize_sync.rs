//! On macOS, a resize commits the window's new size before the page has a frame of that size. Then the window shows a
//! page laid out for the old size, or white where the page has not grown yet. So the commit must wait for the page.
//!
//! Before the page area tells the active tab its new size, Ladybird's Compositor starts to hold the changes to the
//! page's layer. Before the window's CoreAnimation transaction commits, the shell waits for a frame at the new size.
//! After the commit, the Compositor releases its changes. So the window server shows the window and the page together.
//! Ladybird's own macOS window uses the same method.
//!
//! The commit waits for one display frame at most. A longer wait would let the window resize only as fast as the page
//! lays out. When the page misses that frame, the commit does not wait for the page again until the resize pauses.
//! Until then, the page lags behind the window, as it does without the wait.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use ladybird_sys as sys;
use objc2::{class, msg_send, runtime::Bool, sel};

use crate::engine::{DeviceSize, WindowId};

/// One frame of a 60 Hz display.
const FRAME_WAIT: Duration = Duration::from_millis(17);
/// After the commit, the shell waits this long at most for the Compositor to release its changes.
const RELEASE_WAIT: Duration = Duration::from_millis(50);
/// A resize ends after this long without a new size. Then the commit waits again for a page that lagged.
const RESIZE_PAUSE: Duration = Duration::from_millis(67);

/// The numbers that `+[CATransaction addCommitHandler:forPhase:]` uses for the phases of a transaction.
const PHASE_PRE_COMMIT: i32 = 1;
const PHASE_POST_COMMIT: i32 = 2;

#[derive(Default)]
struct State {
    /// A synchronized resize added its commit handlers, and the transaction has not committed yet.
    pending: bool,
    last_resize: Option<Instant>,
    /// The page missed the last frame that the commit waited for.
    lags: bool,
}

pub struct ResizeSync {
    window: WindowId,
    state: RefCell<State>,
}

impl ResizeSync {
    pub fn new(window: WindowId) -> Rc<Self> {
        Rc::new(Self {
            window,
            state: RefCell::default(),
        })
    }

    /// Call this before the page area tells its tab the new size. Call it while GPUI paints the window, in the
    /// transaction that commits the window's new size.
    pub fn will_resize(self: &Rc<Self>, size: DeviceSize) {
        {
            let mut state = self.state.borrow_mut();
            if state.pending {
                return;
            }
            let now = Instant::now();
            if state
                .last_resize
                .is_none_or(|last| now.duration_since(last) >= RESIZE_PAUSE)
            {
                state.lags = false;
            }
            state.last_resize = Some(now);
            if state.lags {
                return;
            }
        }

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

        let token = sys::zb_window_begin_synchronized_resize(self.window);
        log::trace!("Resizing the page with the window to {size:?}");
        self.state.borrow_mut().pending = true;

        let this = self.clone();
        let before_commit = block2::RcBlock::new(move || this.await_frame(token, size));
        let this = self.clone();
        let after_commit = block2::RcBlock::new(move || this.release(token));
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

    fn await_frame(&self, token: u64, size: DeviceSize) {
        let arrived = sys::zb_window_await_synchronized_resize_frame(
            self.window,
            token,
            size.width,
            size.height,
            FRAME_WAIT.as_millis() as u32,
        );
        log::trace!("The page's frame at {size:?} came in time for the window's: {arrived}");
        if !arrived {
            self.state.borrow_mut().lags = true;
        }
    }

    fn release(&self, token: u64) {
        log::trace!("The window committed its new size");
        self.state.borrow_mut().pending = false;
        sys::zb_window_commit_synchronized_resize(
            self.window,
            token,
            RELEASE_WAIT.as_millis() as u32,
        );
    }
}
