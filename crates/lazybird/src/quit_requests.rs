//! On macOS, the Dock's Quit, a logout and a shutdown ask the app to quit with an Apple event, not with the app's own
//! action. GPUI's app delegate does not handle that question, so the app would quit without asking its pages.

use std::{cell::Cell, rc::Rc, sync::OnceLock};

use futures::{StreamExt as _, channel::mpsc};
use gpui::App;
use objc2::{
    class, ffi, msg_send,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel,
};

use crate::hub::Hub;

// The values of NSApplicationTerminateReply.
const TERMINATE_NOW: usize = 1;
const TERMINATE_LATER: usize = 2;

static REQUESTS: OnceLock<mpsc::UnboundedSender<()>> = OnceLock::new();

pub fn handle(cx: &mut App) {
    let (sender, mut requests) = mpsc::unbounded();
    if REQUESTS.set(sender).is_err() || !answer_for_app_delegate() {
        log::error!("Unable to ask the pages when macOS asks Lazybird to quit");
        return;
    }
    cx.spawn(async move |cx| {
        while requests.next().await.is_some() {
            let macos_waits = Rc::new(Cell::new(true));
            let may_quit = Rc::new(Cell::new(false));
            cx.update(|cx| {
                let (macos_waits, may_quit) = (macos_waits.clone(), may_quit.clone());
                Hub::ask_to_quit(
                    move |cx| {
                        if macos_waits.get() {
                            may_quit.set(true);
                        } else {
                            cx.quit();
                        }
                    },
                    cx,
                )
            });
            // The app takes no input until macOS has its answer. So when a page asks, the answer is no, and the app
            // quits by itself after the user left the page.
            macos_waits.set(false);
            // SAFETY: This runs on the main thread. No update of the app is running, since AppKit can call back.
            unsafe {
                let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![
                    app,
                    replyToApplicationShouldTerminate: Bool::new(may_quit.get())
                ];
            }
        }
    })
    .detach();
}

/// Returns whether AppKit now asks `application_should_terminate`.
fn answer_for_app_delegate() -> bool {
    // SAFETY: This runs on the main thread. The function has the signature of the method, as its type encoding says.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        let Some(delegate_class) = delegate.as_ref().map(AnyObject::class) else {
            return false;
        };
        let method: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize =
            application_should_terminate;
        ffi::class_addMethod(
            std::ptr::from_ref::<AnyClass>(delegate_class).cast_mut(),
            sel!(applicationShouldTerminate:),
            std::mem::transmute::<
                extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize,
                Imp,
            >(method),
            c"Q@:@".as_ptr(),
        )
        .as_bool()
    }
}

extern "C-unwind" fn application_should_terminate(
    _: &AnyObject,
    _: Sel,
    _: *mut AnyObject,
) -> usize {
    // SAFETY: AppKit calls this on the main thread.
    let apple_event: *mut AnyObject = unsafe {
        let manager: *mut AnyObject =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        msg_send![manager, currentAppleEvent]
    };
    // Without an event, Lazybird itself quits, after it asked. GPUI then blocks the main queue, so an answer that comes
    // later would never come.
    if apple_event.is_null() {
        return TERMINATE_NOW;
    }
    match REQUESTS.get().map(|requests| requests.unbounded_send(())) {
        Some(Ok(())) => TERMINATE_LATER,
        _ => TERMINATE_NOW,
    }
}
