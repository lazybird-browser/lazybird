//! The system's open panel for a page's file input, on macOS, which offers only the files the input accepts. GPUI's
//! own open panel has no way to say which files those are.

use std::{cell::RefCell, ffi::CStr, path::PathBuf};

use futures::channel::oneshot;
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};

#[link(name = "UniformTypeIdentifiers", kind = "framework")]
unsafe extern "C" {}

/// `NSModalResponseOK`.
const RESPONSE_OK: isize = 1;

/// Asks the user for files to give the page, of the types that `accept` names: MIME types such as `image/*` or
/// `application/pdf`, or extensions such as `.png`. Any file goes when `accept` names none, or one the system does not
/// know. Returns the files the user chose, or none when they cancelled.
pub async fn choose_files(allow_multiple: bool, accept: Vec<String>) -> Vec<PathBuf> {
    let (sender, receiver) = oneshot::channel();
    // SAFETY: The panel is made and shown on the main thread, which runs this task. Its completion handler, which AppKit
    // copies, runs there too, once.
    unsafe {
        let panel: *mut AnyObject = msg_send![class!(NSOpenPanel), openPanel];
        let Some(panel) = Retained::retain(panel) else {
            return Vec::new();
        };
        let _: () = msg_send![&*panel, setCanChooseFiles: true];
        let _: () = msg_send![&*panel, setCanChooseDirectories: false];
        let _: () = msg_send![&*panel, setAllowsMultipleSelection: allow_multiple];
        let prompt = ns_string("Choose");
        let _: () = msg_send![&*panel, setPrompt: &*prompt];
        if let Some(types) = content_types(&accept) {
            let count: usize = msg_send![&*types, count];
            log::debug!("The open panel offers {count} types of files, for {accept:?}");
            let _: () = msg_send![&*panel, setAllowedContentTypes: &*types];
        }

        let sender = RefCell::new(Some(sender));
        let handler_panel = panel.clone();
        let handler = block2::RcBlock::new(move |response: isize| {
            let paths = if response == RESPONSE_OK {
                chosen_paths(&handler_panel)
            } else {
                Vec::new()
            };
            if let Some(sender) = sender.borrow_mut().take() {
                sender.send(paths).ok();
            }
        });
        let _: () = msg_send![&*panel, beginWithCompletionHandler: &*handler];
    }
    receiver.await.unwrap_or_default()
}

/// The `UTType`s of what `accept` names, unless it names nothing, or something the system does not know.
///
/// # Safety
///
/// Must be called on the main thread.
unsafe fn content_types(accept: &[String]) -> Option<Retained<AnyObject>> {
    if accept.is_empty() {
        return None;
    }
    // SAFETY: Making an array and the types has no requirements beyond the main thread, which the caller is on.
    unsafe {
        let types: *mut AnyObject = msg_send![class!(NSMutableArray), array];
        let types = Retained::retain(types)?;
        for entry in accept {
            let entry = entry.trim().to_ascii_lowercase();
            let content_type: *mut AnyObject = if let Some(extension) = entry.strip_prefix('.') {
                msg_send![class!(UTType), typeWithFilenameExtension: &*ns_string(extension)]
            } else if let Some(kind) = entry.strip_suffix("/*") {
                let identifier = match kind {
                    "image" => "public.image",
                    "video" => "public.movie",
                    "audio" => "public.audio",
                    "text" => "public.text",
                    _ => return None,
                };
                msg_send![class!(UTType), typeWithIdentifier: &*ns_string(identifier)]
            } else {
                msg_send![class!(UTType), typeWithMIMEType: &*ns_string(&entry)]
            };
            if content_type.is_null() {
                return None;
            }
            let _: () = msg_send![&*types, addObject: content_type];
        }
        Some(types)
    }
}

/// # Safety
///
/// `panel` must be an `NSOpenPanel` that the user just closed with its default button.
unsafe fn chosen_paths(panel: &AnyObject) -> Vec<PathBuf> {
    // SAFETY: The caller passes an open panel, whose URLs are file URLs.
    unsafe {
        let urls: *mut AnyObject = msg_send![panel, URLs];
        if urls.is_null() {
            return Vec::new();
        }
        let count: usize = msg_send![urls, count];
        (0..count)
            .filter_map(|index| {
                let url: *mut AnyObject = msg_send![urls, objectAtIndex: index];
                let is_file: Bool = msg_send![url, isFileURL];
                if !is_file.as_bool() {
                    return None;
                }
                let path: *mut AnyObject = msg_send![url, path];
                let utf8: *const std::ffi::c_char = msg_send![path, UTF8String];
                (!utf8.is_null())
                    .then(|| PathBuf::from(CStr::from_ptr(utf8).to_string_lossy().into_owned()))
            })
            .collect()
    }
}

fn ns_string(text: &str) -> Retained<AnyObject> {
    let text = std::ffi::CString::new(text).unwrap_or_default();
    // SAFETY: NSString copies the C string, and returns an object that the caller owns.
    unsafe {
        let string: *mut AnyObject = msg_send![class!(NSString), alloc];
        let string: *mut AnyObject = msg_send![string, initWithUTF8String: text.as_ptr()];
        Retained::from_raw(string).expect("NSString of a C string")
    }
}
