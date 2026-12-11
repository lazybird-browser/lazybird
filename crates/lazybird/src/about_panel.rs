//! On macOS, About Lazybird shows AppKit's standard About panel, as Mac apps do.

use std::ffi::CString;

use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

unsafe extern "C" {
    static NSFontAttributeName: &'static AnyObject;
    static NSForegroundColorAttributeName: &'static AnyObject;
    static NSParagraphStyleAttributeName: &'static AnyObject;
}

// AppKit uses iOS's values of NSTextAlignment on Apple silicon, where centered is 1, and its own on Intel.
const TEXT_ALIGNMENT_CENTER: isize = if cfg!(target_arch = "x86_64") { 2 } else { 1 };

pub fn show(version: &str, ladybird_commit: &str) {
    let commit = ladybird_commit.get(..10).unwrap_or(ladybird_commit);
    let credits_text = ns_string(&format!("Built on the Ladybird engine, from {commit}."));
    // SAFETY: This runs on the main thread. The objects are owned or autoreleased, and NSDictionary and
    // NSAttributedString retain what they are given.
    unsafe {
        let font_size: f64 = msg_send![class!(NSFont), smallSystemFontSize];
        let font: Retained<AnyObject> = msg_send![class!(NSFont), systemFontOfSize: font_size];
        let color: Retained<AnyObject> = msg_send![class!(NSColor), secondaryLabelColor];
        let paragraph: Retained<AnyObject> = msg_send![class!(NSMutableParagraphStyle), new];
        let _: () = msg_send![&*paragraph, setAlignment: TEXT_ALIGNMENT_CENTER];
        let attributes = dictionary(&[
            (NSFontAttributeName, &font),
            (NSForegroundColorAttributeName, &color),
            (NSParagraphStyleAttributeName, &paragraph),
        ]);
        let credits: *mut AnyObject = msg_send![class!(NSAttributedString), alloc];
        let credits: *mut AnyObject =
            msg_send![credits, initWithString: &*credits_text, attributes: &*attributes];
        let Some(credits) = Retained::from_raw(credits) else {
            log::error!("AppKit could not make the About panel's credits");
            return;
        };

        let application: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        // Run from the build, the panel would show the icon of the executable's folder, not the one the app set.
        let icon: Retained<AnyObject> = msg_send![&*application, applicationIconImage];
        let options = [
            ("ApplicationIcon", icon),
            ("ApplicationName", ns_string("Lazybird")),
            ("ApplicationVersion", ns_string(version)),
            // An empty build version leaves out the parentheses that would repeat the version.
            ("Version", ns_string("")),
            ("Credits", credits),
            (
                "Copyright",
                ns_string("Copyright © 2026 the Lazybird developers. MIT License."),
            ),
        ]
        .map(|(key, value)| (ns_string(key), value));
        let options = dictionary(
            &options
                .iter()
                .map(|(key, value)| (&**key, value))
                .collect::<Vec<_>>(),
        );
        let _: () = msg_send![&*application, orderFrontStandardAboutPanelWithOptions: &*options];
    }
}

/// # Safety
///
/// Call this on the main thread.
unsafe fn dictionary(entries: &[(&AnyObject, &Retained<AnyObject>)]) -> Retained<AnyObject> {
    let keys: Vec<*const AnyObject> = entries.iter().map(|(key, _)| *key as *const _).collect();
    let values: Vec<*const AnyObject> = entries
        .iter()
        .map(|(_, value)| Retained::as_ptr(value))
        .collect();
    // SAFETY: Both arrays hold `entries.len()` live objects, which NSDictionary retains.
    unsafe {
        msg_send![
            class!(NSDictionary),
            dictionaryWithObjects: values.as_ptr(),
            forKeys: keys.as_ptr(),
            count: entries.len()
        ]
    }
}

fn ns_string(text: &str) -> Retained<AnyObject> {
    let text = CString::new(text).unwrap_or_default();
    // SAFETY: NSString copies the C string and returns an object that the caller owns.
    unsafe {
        let string: *mut AnyObject = msg_send![class!(NSString), alloc];
        let string: *mut AnyObject = msg_send![string, initWithUTF8String: text.as_ptr()];
        Retained::from_raw(string).expect("NSString of a C string")
    }
}
