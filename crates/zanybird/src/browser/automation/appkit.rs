//! AppKit delivers a posted mouse event to the window as it delivers an event from the user.

use std::{ffi::CString, time::Duration};

use gpui::{App, AppContext as _, AsyncApp, Modifiers, Pixels, Point, Window};
use objc2::{
    class,
    encode::{Encoding, RefEncode},
    msg_send,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::MouseEventKind;
use crate::hub::Hub;

/// The event's `NSEventType` and button number.
fn event_type_and_button(kind: MouseEventKind) -> (usize, i64) {
    match kind {
        MouseEventKind::LeftDown => (1, 0),
        MouseEventKind::LeftUp => (2, 0),
        MouseEventKind::RightDown => (3, 1),
        MouseEventKind::RightUp => (4, 1),
        MouseEventKind::LeftDragged => (6, 0),
    }
}

/// The same bits as `NSEventModifierFlags`.
fn modifier_flags(modifiers: Modifiers) -> usize {
    let Modifiers {
        control,
        alt,
        shift,
        platform,
        function: _,
    } = modifiers;
    (usize::from(shift) << 17)
        | (usize::from(control) << 18)
        | (usize::from(alt) << 19)
        | (usize::from(platform) << 20)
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
    // Apple deprecated this function in macOS 14 for ScreenCaptureKit. ScreenCaptureKit captures asynchronously. This
    // function still works, and it needs no permission for the windows of this process.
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

fn ns_window(window: &Window) -> Result<Retained<AnyObject>, String> {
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

/// AppKit delivers the event later, as it delivers an event from the user. `position` is in points, from the top left
/// of the window's content.
pub fn post_mouse(
    window: &mut Window,
    _: &mut App,
    kind: MouseEventKind,
    position: Point<Pixels>,
    click_count: usize,
    modifiers: Modifiers,
) -> Result<(), String> {
    let ns_window = ns_window(window)?;
    let (event_type, button) = event_type_and_button(kind);
    // SAFETY: `ns_window` is a live NSWindow. The NSEvents are autoreleased. The CGEvent belongs to the first NSEvent.
    // That NSEvent lives until after the code makes the second NSEvent.
    unsafe {
        let number: isize = msg_send![&*ns_window, windowNumber];
        let location = CGPoint::new(
            f64::from(position.x.as_f32()),
            content_height(&ns_window) - f64::from(position.y.as_f32()),
        );
        let event: *mut AnyObject = msg_send![
            class!(NSEvent),
            mouseEventWithType: event_type,
            location: location,
            modifierFlags: modifier_flags(modifiers),
            timestamp: 0f64,
            windowNumber: number,
            context: std::ptr::null::<AnyObject>(),
            eventNumber: 0isize,
            clickCount: click_count as isize,
            pressure: 1f32
        ];
        if event.is_null() {
            return Ok(());
        }
        // The NSEvent factory takes no button number and sets it to 0. GPUI reads 0 as the left button for every event
        // type. So make the event again from its CGEvent, with the button set.
        let cg_event: *mut CGEvent = msg_send![event, CGEvent];
        CGEventSetIntegerValueField(cg_event, FIELD_MOUSE_BUTTON_NUMBER, button);
        let event: *mut AnyObject = msg_send![class!(NSEvent), eventWithCGEvent: cg_event];
        if !event.is_null() {
            post(event);
        }
    }
    Ok(())
}

/// The PNG shows the window as the screen shows it. Returns the size of the image in pixels.
pub fn capture(window: &Window, path: &str) -> Result<(usize, usize), String> {
    let ns_window = ns_window(window)?;
    let path = CString::new(path).map_err(|_| "the path has a NUL in it")?;
    autoreleasepool(|_| {
        // SAFETY: `ns_window` is a live NSWindow. The code releases the image after it makes the bitmap from it. The
        // bitmap copies what it needs. This function owns the bitmap. The data of the bitmap is autoreleased in this
        // pool.
        unsafe {
            let number: isize = msg_send![&*ns_window, windowNumber];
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

/// Resizes the focused window in steps, one frame apart, as a drag of its corner does. The top left of the window stays
/// where it is.
pub async fn resize(width: f64, height: f64, steps: u64, cx: &mut AsyncApp) -> Result<(), String> {
    let ns_window = cx.update(|cx| {
        let handle = Hub::global(cx)
            .focused_window()
            .ok_or("no browser window is open")?;
        cx.update_window(handle.into(), |_, window, _| ns_window(window))
            .map_err(|error| format!("{error:#}"))?
    })?;
    let start = frame(&ns_window);
    let top = start.origin.y + start.size.height;
    for step in 1..=steps {
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
        let t = step as f64 / steps as f64;
        let mut frame: CGRect = start;
        frame.size.width = start.size.width + (width - start.size.width) * t;
        frame.size.height = start.size.height + (height - start.size.height) * t;
        frame.origin.y = top - frame.size.height;
        set_frame(&ns_window, frame);
    }
    Ok(())
}

/// In screen points, from the bottom left.
fn frame(ns_window: &AnyObject) -> CGRect {
    // SAFETY: `ns_window` is a live NSWindow.
    unsafe { msg_send![ns_window, frame] }
}

/// AppKit tells GPUI about the change before this function returns. So call it outside any update.
fn set_frame(ns_window: &AnyObject, frame: CGRect) {
    // SAFETY: `ns_window` is a live NSWindow, and this runs on the main thread.
    unsafe {
        let _: () = msg_send![ns_window, setFrame: frame, display: true, animate: false];
    }
}

/// In points.
unsafe fn content_height(ns_window: &AnyObject) -> f64 {
    // SAFETY: `ns_window` is a live NSWindow, which always has a content view.
    unsafe {
        let content: *mut AnyObject = msg_send![ns_window, contentView];
        let frame: CGRect = msg_send![content, frame];
        frame.size.height
    }
}

unsafe fn post(event: *mut AnyObject) {
    // SAFETY: `event` is a live NSEvent, and this runs on the main thread.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, postEvent: event, atStart: false];
    }
}
