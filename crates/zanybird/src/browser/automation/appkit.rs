//! What the automation channel does through AppKit: it posts mouse buttons' events to the window, which AppKit delivers
//! as it delivers a user's, captures the window as the screen shows it, and resizes it as a user's drag would.

use std::ffi::CString;

use gpui::Window;
use objc2::{
    class,
    encode::{Encoding, RefEncode},
    msg_send,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// What a posted mouse event does. There is no move: AppKit hands a view the moves that its tracking areas see the
/// pointer make, which a posted event isn't.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseEventKind {
    LeftDown,
    LeftUp,
    RightDown,
    RightUp,
    LeftDragged,
}

impl MouseEventKind {
    /// The event's `NSEventType` and button number.
    fn event_type_and_button(self) -> (usize, i64) {
        match self {
            Self::LeftDown => (1, 0),
            Self::LeftUp => (2, 0),
            Self::RightDown => (3, 1),
            Self::RightUp => (4, 1),
            Self::LeftDragged => (6, 0),
        }
    }
}

/// The keys held during a posted event, as `NSEventModifierFlags`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ModifierFlags(pub usize);

impl ModifierFlags {
    /// The flags of the named keys: `shift`, `control`, `alt` and `command`.
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
        let mut flags = 0;
        for name in names {
            flags |= match name {
                "shift" => 1 << 17,
                "control" => 1 << 18,
                "alt" => 1 << 19,
                "command" => 1 << 20,
                other => return Err(format!("no modifier {other:?}")),
            };
        }
        Ok(Self(flags))
    }
}

#[repr(C)]
struct CGImage {
    _private: [u8; 0],
}

// SAFETY: A CGImageRef points to an opaque struct named CGImage.
unsafe impl RefEncode for CGImage {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

#[repr(C)]
struct CGEvent {
    _private: [u8; 0],
}

// SAFETY: A CGEventRef points to an opaque struct named __CGEvent.
unsafe impl RefEncode for CGEvent {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
}

// kCGWindowListOptionIncludingWindow
const WINDOW_LIST_INCLUDING_WINDOW: u32 = 1 << 3;
// kCGWindowImageBoundsIgnoreFraming
const WINDOW_IMAGE_BOUNDS_IGNORE_FRAMING: u32 = 1 << 0;
// kCGMouseEventButtonNumber
const FIELD_MOUSE_BUTTON_NUMBER: u32 = 3;
// NSBitmapImageFileTypePNG
const BITMAP_FILE_TYPE_PNG: usize = 4;

unsafe extern "C" {
    // NB: Deprecated since macOS 14 in favor of ScreenCaptureKit, whose captures are asynchronous, but it still works
    // and needs no permission for the process's own windows.
    fn CGWindowListCreateImage(
        bounds: CGRect,
        list_option: u32,
        window_id: u32,
        image_option: u32,
    ) -> *mut CGImage;
    fn CGImageGetWidth(image: *mut CGImage) -> usize;
    fn CGImageGetHeight(image: *mut CGImage) -> usize;
    fn CGImageRelease(image: *mut CGImage);
    fn CGEventSetIntegerValueField(event: *mut CGEvent, field: u32, value: i64);
}

/// The window's `NSWindow`.
pub fn ns_window(window: &Window) -> Result<Retained<AnyObject>, String> {
    let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("the window isn't an AppKit window".into());
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: `view` is the window's live NSView, and this runs on the main thread.
    let ns_window: *mut AnyObject = unsafe { msg_send![view, window] };
    // SAFETY: `ns_window` is null or the view's live NSWindow.
    unsafe { Retained::retain(ns_window) }.ok_or_else(|| "the view has no window".into())
}

/// Posts a mouse event at a position of the window's content, in points from its top left.
pub fn post_mouse(
    ns_window: &AnyObject,
    kind: MouseEventKind,
    position: CGPoint,
    click_count: isize,
    modifiers: ModifierFlags,
) {
    let (event_type, button) = kind.event_type_and_button();
    // SAFETY: `ns_window` is a live NSWindow. The NSEvents are autoreleased, and the CGEvent belongs to the first one,
    // which outlives the second one's making.
    unsafe {
        let number: isize = msg_send![ns_window, windowNumber];
        let event: *mut AnyObject = msg_send![
            class!(NSEvent),
            mouseEventWithType: event_type,
            location: CGPoint::new(position.x, content_height(ns_window) - position.y),
            modifierFlags: modifiers.0,
            timestamp: 0f64,
            windowNumber: number,
            context: std::ptr::null::<AnyObject>(),
            eventNumber: 0isize,
            clickCount: click_count,
            pressure: 1f32
        ];
        if event.is_null() {
            return;
        }
        // NB: NSEvent's factory has no button number, and leaves it 0, which GPUI reads as the left button whatever
        // the event's type, so the event is made again from its CGEvent with the button set.
        let cg_event: *mut CGEvent = msg_send![event, CGEvent];
        CGEventSetIntegerValueField(cg_event, FIELD_MOUSE_BUTTON_NUMBER, button);
        let event: *mut AnyObject = msg_send![class!(NSEvent), eventWithCGEvent: cg_event];
        if !event.is_null() {
            post(event);
        }
    }
}

/// Writes a PNG of the window as the screen shows it, and returns its size in pixels.
pub fn capture(ns_window: &AnyObject, path: &str) -> Result<(usize, usize), String> {
    let path = CString::new(path).map_err(|_| "the path has a NUL in it")?;
    autoreleasepool(|_| {
        // SAFETY: `ns_window` is a live NSWindow. The image is released after the bitmap made from it, which copies
        // what it needs; the bitmap is owned here, and its data is autoreleased within this pool.
        unsafe {
            let number: isize = msg_send![ns_window, windowNumber];
            let null_rect = CGRect::new(
                CGPoint::new(f64::INFINITY, f64::INFINITY),
                CGSize::new(0., 0.),
            );
            let image = CGWindowListCreateImage(
                null_rect,
                WINDOW_LIST_INCLUDING_WINDOW,
                number as u32,
                WINDOW_IMAGE_BOUNDS_IGNORE_FRAMING,
            );
            if image.is_null() {
                return Err("the window server gave no image of the window".into());
            }
            let size = (CGImageGetWidth(image), CGImageGetHeight(image));
            let bitmap: *mut AnyObject = msg_send![class!(NSBitmapImageRep), alloc];
            let bitmap: *mut AnyObject = msg_send![bitmap, initWithCGImage: image];
            CGImageRelease(image);
            let Some(bitmap) = Retained::from_raw(bitmap) else {
                return Err("the image couldn't be read".into());
            };
            let properties: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
            let data: *mut AnyObject = msg_send![
                &*bitmap,
                representationUsingType: BITMAP_FILE_TYPE_PNG,
                properties: properties
            ];
            let path: *mut AnyObject =
                msg_send![class!(NSString), stringWithUTF8String: path.as_ptr()];
            let written: bool = msg_send![data, writeToFile: path, atomically: true];
            if written {
                Ok(size)
            } else {
                Err("the PNG couldn't be written".into())
            }
        }
    })
}

/// The window's frame, in screen points from the bottom left.
pub fn frame(ns_window: &AnyObject) -> CGRect {
    // SAFETY: `ns_window` is a live NSWindow.
    unsafe { msg_send![ns_window, frame] }
}

/// Moves and resizes the window. AppKit tells GPUI of the change before this returns, so it runs outside any update.
pub fn set_frame(ns_window: &AnyObject, frame: CGRect) {
    // SAFETY: `ns_window` is a live NSWindow, and this runs on the main thread.
    unsafe {
        let _: () = msg_send![ns_window, setFrame: frame, display: true, animate: false];
    }
}

/// The height of the window's content view, in points.
unsafe fn content_height(ns_window: &AnyObject) -> f64 {
    // SAFETY: `ns_window` is a live NSWindow, which always has a content view.
    unsafe {
        let content: *mut AnyObject = msg_send![ns_window, contentView];
        let frame: CGRect = msg_send![content, frame];
        frame.size.height
    }
}

/// Adds the event to the end of the application's queue.
unsafe fn post(event: *mut AnyObject) {
    // SAFETY: `event` is a live NSEvent, and this runs on the main thread.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, postEvent: event, atStart: false];
    }
}
