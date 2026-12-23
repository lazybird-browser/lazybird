//! The system's definition popover, as Look Up shows it in other apps. The font logic follows Ladybird's
//! `UI/Qt/DictionaryLookup.mm`.
//!
//! The popover shows from the window's content view, not from a page view. So it shows over a page that the window
//! paints itself, as with copied frames, as over one that a native view shows.

use std::ffi::CString;

use gpui::{Pixels, Point, Window};
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};
use objc2_core_foundation::{CGPoint, CGRect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::engine::LookUpFont;

// NSFontTraitMask
const ITALIC_FONT_MASK: usize = 0x1;

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontOpticalSizeAttribute: *const AnyObject;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSFontAttributeName: *const AnyObject;
    static NSFontWeightRegular: f64;
    static NSFontWeightMedium: f64;
    static NSFontWeightSemibold: f64;
    static NSFontWeightBold: f64;
    static NSFontWeightHeavy: f64;
    static NSFontWeightBlack: f64;
}

/// Shows the definition of `text` with the start of its baseline at `position`, in window coordinates. AppKit draws the
/// text over the page's text in `font`.
pub fn show(window: &Window, text: &str, font: Option<&LookUpFont>, position: Point<Pixels>) {
    if text.is_empty() {
        return;
    }
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: The pointer is the window's live NSView. Windows exist only on the main thread, so this code runs there.
    unsafe {
        let attributed_text = attributed_text(text, font);
        let is_flipped: Bool = msg_send![view, isFlipped];
        let bounds: CGRect = msg_send![view, bounds];
        let x = f64::from(position.x.as_f32());
        let y = f64::from(position.y.as_f32());
        let point = if is_flipped.as_bool() {
            CGPoint::new(x, y)
        } else {
            CGPoint::new(x, bounds.size.height - y)
        };
        let _: () = msg_send![
            view,
            showDefinitionForAttributedString: &*attributed_text,
            atPoint: point
        ];
    }
}

/// # Safety
///
/// Runs on the main thread.
unsafe fn attributed_text(text: &str, font: Option<&LookUpFont>) -> Retained<AnyObject> {
    let text = ns_string(text);
    // SAFETY: The caller runs this on the main thread, which AppKit's fonts need.
    unsafe {
        let attributed: *mut AnyObject = msg_send![class!(NSAttributedString), alloc];
        let ns_font = font.and_then(|font| ns_font(font));
        let attributed: *mut AnyObject = match ns_font {
            Some(ns_font) => {
                let attributes: *mut AnyObject = msg_send![
                    class!(NSDictionary),
                    dictionaryWithObject: &*ns_font,
                    forKey: NSFontAttributeName
                ];
                msg_send![attributed, initWithString: &*text, attributes: attributes]
            }
            None => msg_send![attributed, initWithString: &*text],
        };
        Retained::from_raw(attributed).expect("NSAttributedString of a string")
    }
}

/// # Safety
///
/// Runs on the main thread.
unsafe fn ns_font(font: &LookUpFont) -> Option<Retained<AnyObject>> {
    if font.point_size <= 0. {
        return None;
    }
    let size = f64::from(font.point_size);
    // SAFETY: The caller runs this on the main thread. Each message returns an autoreleased object or nil.
    unsafe {
        let manager: *mut AnyObject = msg_send![class!(NSFontManager), sharedFontManager];
        let traits = if font.italic { ITALIC_FONT_MASK } else { 0 };
        let family = ns_string(&font.family);
        let mut ns_font: Option<Retained<AnyObject>> = msg_send![
            manager,
            fontWithFamily: &*family,
            traits: traits,
            weight: (font.weight / 100) as isize,
            size: size
        ];
        if ns_font.is_none() {
            let weight = system_font_weight(font.weight);
            let system: Option<Retained<AnyObject>> =
                msg_send![class!(NSFont), systemFontOfSize: size, weight: weight];
            ns_font = match system {
                Some(system) if font.italic => {
                    msg_send![manager, convertFont: &*system, toHaveTrait: ITALIC_FONT_MASK]
                }
                system => system,
            };
        }
        let ns_font = ns_font?;
        let Some(optical_size) = font.optical_size else {
            return Some(ns_font);
        };
        // AppKit picks the optical size from the point size, which grows with the zoom. The glyphs and tracking of
        // that optical size would no longer cover the word as the page draws it.
        let descriptor: *mut AnyObject = msg_send![&*ns_font, fontDescriptor];
        let value: *mut AnyObject = msg_send![class!(NSNumber), numberWithFloat: optical_size];
        let attributes: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: value,
            forKey: kCTFontOpticalSizeAttribute
        ];
        let descriptor: *mut AnyObject =
            msg_send![descriptor, fontDescriptorByAddingAttributes: attributes];
        let point_size: f64 = msg_send![&*ns_font, pointSize];
        let with_optical_size: Option<Retained<AnyObject>> =
            msg_send![class!(NSFont), fontWithDescriptor: descriptor, size: point_size];
        Some(with_optical_size.unwrap_or(ns_font))
    }
}

fn system_font_weight(css_weight: u16) -> f64 {
    // SAFETY: AppKit's constants are set before any code runs.
    unsafe {
        match css_weight {
            900.. => NSFontWeightBlack,
            800.. => NSFontWeightHeavy,
            700.. => NSFontWeightBold,
            600.. => NSFontWeightSemibold,
            500.. => NSFontWeightMedium,
            _ => NSFontWeightRegular,
        }
    }
}

fn ns_string(text: &str) -> Retained<AnyObject> {
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: NSString copies the C string and returns an object that the caller owns.
    unsafe {
        let string: *mut AnyObject = msg_send![class!(NSString), alloc];
        let string: *mut AnyObject = msg_send![string, initWithUTF8String: text.as_ptr()];
        Retained::from_raw(string).unwrap_or_else(|| {
            let empty: *mut AnyObject = msg_send![class!(NSString), string];
            Retained::retain(empty).expect("an empty NSString")
        })
    }
}
