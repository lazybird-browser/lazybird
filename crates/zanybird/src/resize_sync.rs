//! Resizing the page together with its window, on macOS, so that the window never shows a page laid out for its old
//! size, or white where the page has not grown into it yet.
//!
//! A resize commits the window's new size before the page has a frame of that size, unless the commit waits for it.
//! Before the page area tells the active tab its new size, it has the Compositor hold its layer's changes. Before the
//! window's CoreAnimation transaction commits, it waits for a frame that the page laid out at the new size; after the
//! commit, the Compositor lets its changes go, so the window server shows the two together. This is how Ladybird's own
//! macOS window does it.
//!
//! The commit waits no longer than a frame of the display, as the window could not resize any faster than the page lays
//! out otherwise. A page that misses that frame is not waited for again until the resizing pauses, and lags behind it
//! until then, as it would without the wait.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use ladybird_sys as sys;
use objc2::{class, msg_send, runtime::Bool, sel};

use crate::engine::{DeviceSize, WindowId};

/// How long the commit waits for the page's frame: a frame of a 60 Hz display.
const FRAME_WAIT: Duration = Duration::from_millis(17);
/// How long the Compositor's changes may take to go, once the commit lets them.
const RELEASE_WAIT: Duration = Duration::from_millis(50);
/// How long without a resize ends one, after which a page that lagged is waited for again.
const RESIZE_PAUSE: Duration = Duration::from_millis(67);

/// The phases of a CoreAnimation transaction, as `+[CATransaction addCommitHandler:forPhase:]` numbers them.
const PHASE_PRE_COMMIT: i32 = 1;
const PHASE_POST_COMMIT: i32 = 2;

#[derive(Default)]
struct State {
    /// A synchronized resize waits for the transaction's commit.
    pending: bool,
    last_resize: Option<Instant>,
    /// The page missed the last frame it was waited for.
    lags: bool,
}

/// The synchronized resizes of one window's page area.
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

    /// The page area is about to tell its tab this new size, as the window resizes. Called while GPUI paints the window,
    /// in the transaction that commits its new size.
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

        // SAFETY: Asking a class whether it responds to a selector has no requirements.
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
        // SAFETY: The handlers run on this thread, in the transaction that is open while the window paints, and
        // CoreAnimation copies them.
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
