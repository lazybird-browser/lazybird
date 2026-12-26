//! GPUI's own open panel cannot limit the files to the types that a page's file input accepts. So this module shows the
//! system's open panel itself.

use std::{cell::RefCell, ffi::CStr, path::PathBuf};

use futures::channel::oneshot;
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};

#[link(name = "UniformTypeIdentifiers", kind = "framework")]
unsafe extern "C" {}

/// The value of AppKit's `NSModalResponseOK`.
const RESPONSE_OK: isize = 1;

/// `accept` holds MIME types such as `image/*` or `application/pdf`, or extensions such as `.png`. If `accept` is empty
/// or names a type that the system does not know, the panel allows any file. `prompt` labels the panel's default
/// button. Returns no files when the user cancels. The panel closes when the future drops.
pub async fn choose_files(
    allow_multiple: bool,
    accept: Vec<String>,
    prompt: &str,
    _: &mut gpui::AsyncWindowContext,
) -> Vec<PathBuf> {
    let (sender, receiver) = oneshot::channel();
    let mut open_panel: OpenPanel;
    // SAFETY: This task runs on the main thread. So the code makes and shows the panel on the main thread. AppKit
    // copies the completion handler and calls it once, on the main thread.
    unsafe {
        let panel: *mut AnyObject = msg_send![class!(NSOpenPanel), openPanel];
        let Some(panel) = Retained::retain(panel) else {
            return Vec::new();
        };
        let _: () = msg_send![&*panel, setCanChooseFiles: true];
        let _: () = msg_send![&*panel, setCanChooseDirectories: false];
        let _: () = msg_send![&*panel, setAllowsMultipleSelection: allow_multiple];
        let prompt = ns_string(prompt);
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
        open_panel = OpenPanel {
            panel,
            is_answered: false,
        };
    }
    let paths = receiver.await.unwrap_or_default();
    open_panel.user_answered();
    paths
}

/// Closes the panel when it drops before the user answered it.
struct OpenPanel {
    panel: Retained<AnyObject>,
    is_answered: bool,
}

impl OpenPanel {
    fn user_answered(&mut self) {
        self.is_answered = true;
    }
}

impl Drop for OpenPanel {
    fn drop(&mut self) {
        if self.is_answered {
            return;
        }
        // SAFETY: The task that holds this runs, and drops it, on the main thread.
        unsafe {
            let _: () = msg_send![&*self.panel, cancel: None::<&AnyObject>];
        }
    }
}

/// Returns `None` when `accept` is empty or names a type that the system does not know.
///
/// # Safety
///
/// The caller must be on the main thread.
unsafe fn content_types(accept: &[String]) -> Option<Retained<AnyObject>> {
    if accept.is_empty() {
        return None;
    }
    // SAFETY: The caller is on the main thread. Making the array and the types needs nothing else.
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
    // SAFETY: The caller passes an open panel. The URLs of an open panel are file URLs.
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
    // SAFETY: NSString copies the C string and returns an object that the caller owns.
    unsafe {
        let string: *mut AnyObject = msg_send![class!(NSString), alloc];
        let string: *mut AnyObject = msg_send![string, initWithUTF8String: text.as_ptr()];
        Retained::from_raw(string).expect("NSString of a C string")
    }
}
