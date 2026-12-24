//! Sparkle updates the macOS app, with its own windows: it asks the user whether to check automatically, and offers
//! each newer release. `script/bundle-macos --updates` puts it in the app, with the feed's address and key in
//! Info.plist. The app loads it when it starts, so the build doesn't need it and an app without it has no updates.

use std::ffi::CString;

use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, Bool},
};

/// Sparkle's standard updater controller, which runs the checks and shows Sparkle's windows.
#[derive(Clone)]
pub struct Sparkle(Retained<AnyObject>);

impl Sparkle {
    /// Loads Sparkle from the app's Frameworks and starts its updater, or returns `None` when the app has no Sparkle.
    pub fn start() -> Option<Self> {
        let executable = std::env::current_exe().ok()?;
        let framework = executable
            .parent()?
            .parent()?
            .join("Frameworks/Sparkle.framework");
        if !framework.exists() {
            return None;
        }
        let path = CString::new(framework.to_str()?).ok()?;
        // SAFETY: This runs on the main thread, after AppKit started. The objects are owned or autoreleased, and the
        // class is Sparkle's, whose initializer takes these arguments.
        unsafe {
            let path: Retained<AnyObject> =
                msg_send![class!(NSString), stringWithUTF8String: path.as_ptr()];
            let bundle: Option<Retained<AnyObject>> =
                msg_send![class!(NSBundle), bundleWithPath: &*path];
            let loaded: Bool = msg_send![&*bundle?, load];
            if !loaded.as_bool() {
                log::error!("Unable to load {}", framework.display());
                return None;
            }
            let class = AnyClass::get(c"SPUStandardUpdaterController")?;
            let controller: Allocated<AnyObject> = msg_send![class, alloc];
            let controller: Option<Retained<AnyObject>> = msg_send![
                controller,
                initWithStartingUpdater: Bool::YES,
                updaterDelegate: None::<&AnyObject>,
                userDriverDelegate: None::<&AnyObject>
            ];
            controller.map(Self)
        }
    }

    /// Checks now, and shows the result in Sparkle's window.
    pub fn check_for_updates(&self) {
        // SAFETY: This runs on the main thread, and the sender may be nil.
        unsafe {
            let _: () = msg_send![&*self.0, checkForUpdates: None::<&AnyObject>];
        }
    }
}
