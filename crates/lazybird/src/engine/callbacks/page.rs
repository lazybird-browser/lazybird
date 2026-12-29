use super::*;
use crate::frame_times;

pub(super) unsafe extern "C" fn on_pointer_lock_changed(
    context: *mut c_void,
    tab: TabId,
    locked: bool,
    host: sys::LbString,
) {
    // SAFETY: The engine calls back with its context. The host is valid for the call.
    let (shared, host) = unsafe { (shared(context), lb_string(host)) };
    shared.send(EngineEvent::PointerLock {
        tab,
        locked,
        host: host.filter(|host| !host.is_empty()),
    });
}

pub(super) unsafe extern "C" fn on_dictionary_lookup(
    context: *mut c_void,
    tab: TabId,
    lookup: *const sys::LbDictionaryLookup,
) {
    // SAFETY: The engine calls back with its context and a lookup. Its strings are valid for the call.
    let (shared, lookup) = unsafe { (shared(context), &*lookup) };
    // SAFETY: As above.
    let Some(text) = (unsafe { lb_string(lookup.text) }) else {
        return;
    };
    let font = lookup.has_style.then(|| LookUpFont {
        // SAFETY: As above.
        family: unsafe { lb_string(lookup.font_family) }.unwrap_or_default(),
        weight: lookup.weight,
        italic: lookup.italic,
        point_size: lookup.point_size,
        optical_size: (lookup.optical_size > 0.).then_some(lookup.optical_size),
    });
    shared.send(EngineEvent::DictionaryLookup(
        tab,
        DictionaryLookup {
            text,
            font,
            position: (lookup.x as f32, lookup.y as f32),
        },
    ));
}

pub(super) unsafe extern "C" fn on_session_history(
    context: *mut c_void,
    tab: TabId,
    back: bool,
    entries: *const sys::LbSessionHistoryEntry,
    entry_count: usize,
) {
    // SAFETY: The engine calls back with its context and `entry_count` entries that are valid for the call.
    let (shared, entries) = unsafe {
        (
            shared(context),
            if entries.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(entries, entry_count)
            },
        )
    };
    let entries = entries
        .iter()
        .map(|entry| SessionHistoryEntry {
            step: entry.step,
            // SAFETY: The strings of the entry are valid for the call.
            url: unsafe { lb_string(entry.url) }.unwrap_or_default(),
            title: unsafe { lb_string(entry.title) }.filter(|title| !title.is_empty()),
        })
        .collect();
    shared.send(EngineEvent::SessionHistory { tab, back, entries });
}

pub(super) unsafe extern "C" fn on_page_background_changed(
    context: *mut c_void,
    tab: TabId,
    color: u32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PageBackgroundChanged(
        tab,
        gpui::rgba(color).into(),
    ));
}

pub(super) unsafe extern "C" fn on_page_crash_changed(
    context: *mut c_void,
    tab: TabId,
    crashed: bool,
    out_of_memory: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let crash = crashed.then_some(if out_of_memory {
        PageCrash::OutOfMemory
    } else {
        PageCrash::Crashed
    });
    shared.send(EngineEvent::PageCrashChanged(tab, crash));
}

pub(super) unsafe extern "C" fn on_tab_preview(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let preview = (width != 0 && height != 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.,
        // SAFETY: The engine passes `height` rows of pixels, `stride` bytes apart. They are valid for the call.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, true) },
    });
    shared.send(EngineEvent::TabPreview(tab, preview));
}

pub(super) unsafe extern "C" fn on_screenshot(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let image = (width != 0 && height != 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.,
        // SAFETY: The engine passes `height` rows of pixels, `stride` bytes apart. They are valid for the call. The
        // frames of a page are opaque, whatever their format says. The page paints its canvas color under them.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, true) },
    });
    shared.send(EngineEvent::Screenshot {
        tab,
        request,
        image,
    });
}

pub(super) unsafe extern "C" fn on_input_method_state(
    context: *mut c_void,
    tab: TabId,
    state: *const sys::LbInputMethodState,
) {
    // SAFETY: The engine calls back with its context and a state that is valid for the call.
    let (shared, state) = unsafe { (shared(context), &*state) };
    shared.send(EngineEvent::InputMethodState(
        tab,
        InputMethodState {
            enabled: state.enabled,
            sensitive: state.sensitive,
            caret: state.has_caret.then_some([
                state.caret_x,
                state.caret_y,
                state.caret_width,
                state.caret_height,
            ]),
        },
    ));
}

pub(super) unsafe extern "C" fn on_find_result(
    context: *mut c_void,
    tab: TabId,
    current_match: u64,
    match_count: i64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::FindResult {
        tab,
        current_match: current_match as usize,
        match_count: usize::try_from(match_count).ok(),
    });
}

pub(super) unsafe extern "C" fn on_script_result(
    context: *mut c_void,
    tab: TabId,
    request_id: u64,
    text: *const c_char,
    text_length: usize,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call. The string can be null.
    let (shared, text) = unsafe { (shared(context), string(text, text_length)) };
    shared.send(EngineEvent::ScriptResult {
        tab,
        request_id,
        text,
    });
}

pub(super) unsafe extern "C" fn on_swipe_available(
    context: *mut c_void,
    tab: TabId,
    gesture: u64,
    back: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::SwipeAvailable { tab, gesture, back });
}

pub(super) unsafe extern "C" fn on_zoom_changed(context: *mut c_void, tab: TabId, zoom_level: f64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ZoomChanged(tab, zoom_level));
}

pub(super) unsafe extern "C" fn on_validation_message(
    context: *mut c_void,
    tab: TabId,
    x: i32,
    y: i32,
    message: *const c_char,
    message_length: usize,
) {
    // SAFETY: The engine calls back with its context and a message that is valid for the call.
    let (shared, message) = unsafe { (shared(context), string(message, message_length)) };
    shared.send(EngineEvent::ValidationMessage {
        tab,
        position: (x as f32, y as f32),
        message: message.unwrap_or_default(),
    });
}

pub(super) unsafe extern "C" fn on_tooltip_changed(
    context: *mut c_void,
    tab: TabId,
    x: i32,
    y: i32,
    text: *const c_char,
    text_length: usize,
) {
    // SAFETY: The engine calls back with its context and a text that is valid for the call. The text can be null.
    let (shared, text) = unsafe { (shared(context), string(text, text_length)) };
    shared.send(EngineEvent::TooltipChanged {
        tab,
        position: (x as f32, y as f32),
        text: text.filter(|text| !text.trim().is_empty()),
    });
}

pub(super) unsafe extern "C" fn on_tab_indicators_changed(
    context: *mut c_void,
    tab: TabId,
    indicators: u32,
    muted: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabIndicators {
        tab,
        indicators: TabIndicators {
            playing_audio: indicators & sys::LB_TAB_INDICATOR_PLAYING_AUDIO != 0,
            using_location: indicators & sys::LB_TAB_INDICATOR_USING_LOCATION != 0,
            using_microphone: indicators & sys::LB_TAB_INDICATOR_USING_MICROPHONE != 0,
            using_camera: indicators & sys::LB_TAB_INDICATOR_USING_CAMERA != 0,
            sharing_display: indicators & sys::LB_TAB_INDICATOR_SHARING_DISPLAY != 0,
        },
        muted,
    });
}

pub(super) unsafe extern "C" fn on_display_sharing_changed(
    context: *mut c_void,
    tab: TabId,
    displays: *const sys::LbSharedDisplay,
    display_count: usize,
) {
    // SAFETY: The engine calls back with its context and `display_count` displays that are valid for the call.
    let (shared, displays) = unsafe {
        (
            shared(context),
            if displays.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(displays, display_count)
            },
        )
    };
    let displays = displays
        .iter()
        .map(|display| SharedDisplay {
            kind: if display.kind == sys::LB_SHARED_DISPLAY_WINDOW {
                SharedDisplayKind::Window
            } else {
                SharedDisplayKind::Screen
            },
            // SAFETY: The label is valid for the call.
            label: unsafe { lb_string(display.label) }.unwrap_or_default(),
        })
        .collect();
    shared.send(EngineEvent::DisplaySharing { tab, displays });
}

pub(super) unsafe extern "C" fn on_title_changed(
    context: *mut c_void,
    tab: TabId,
    title: *const c_char,
    title_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, title) = unsafe { (shared(context), string(title, title_length)) };
    shared.send(EngineEvent::TitleChanged(tab, title.unwrap_or_default()));
}

pub(super) unsafe extern "C" fn on_url_changed(
    context: *mut c_void,
    tab: TabId,
    address: *const sys::LbPageAddress,
) {
    // SAFETY: The engine calls back with its context and an address whose strings are valid for the call.
    let (shared, address) = unsafe { (shared(context), &*address) };
    // SAFETY: As above.
    let text = |string| unsafe { lb_string(string) }.unwrap_or_default();
    shared.send(EngineEvent::UrlChanged {
        tab,
        url: text(address.url),
        address: PageAddress {
            address_text: text(address.address_text),
            display_text: text(address.display_text),
            host: text(address.host),
            is_insecure: address.is_insecure,
        },
    });
}

pub(super) unsafe extern "C" fn on_loading_changed(
    context: *mut c_void,
    tab: TabId,
    is_loading: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::LoadingChanged(tab, is_loading));
}

pub(super) unsafe extern "C" fn on_navigation_changed(
    context: *mut c_void,
    tab: TabId,
    can_go_back: bool,
    can_go_forward: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::NavigationChanged {
        tab,
        can_go_back,
        can_go_forward,
    });
}

#[allow(clippy::too_many_arguments, reason = "the signature of the C callback")]
pub(super) unsafe extern "C" fn on_frame(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
    device_pixel_ratio: f64,
) {
    if width == 0 || height == 0 || bgra.is_null() {
        return;
    }
    let copy_started = frame_times::now();
    // SAFETY: The engine calls back with its context and a frame of `height` rows, `stride` bytes apart.
    let (shared, bgra) = unsafe {
        (
            shared(context),
            copy_pixels(width, height, stride, bgra, opaque),
        )
    };
    let frame = Frame {
        width,
        height,
        device_pixel_ratio: device_pixel_ratio as f32,
        bgra,
    };
    // Send `FrameReady` only for an empty slot. For a full slot, the engine already sent it, and the shell did not take
    // the frame yet.
    let mut frames = shared.frames.lock();
    frame_times::copied(tab, width, height, copy_started);
    let slot_was_empty = frames.insert(tab, frame).is_none();
    drop(frames);
    if slot_was_empty {
        shared.send(EngineEvent::FrameReady(tab));
    }
}

pub(super) unsafe extern "C" fn on_favicon_changed(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let favicon = (width > 0 && height > 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.0,
        // SAFETY: The engine passes an image of `height` rows, `stride` bytes apart.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, false) },
    });
    shared.send(EngineEvent::FaviconChanged(tab, favicon));
}

pub(super) unsafe extern "C" fn on_cursor_changed(context: *mut c_void, tab: TabId, cursor: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let style = match cursor {
        sys::LB_CURSOR_HIDDEN => {
            shared.send(EngineEvent::CursorChanged(tab, PageCursor::Hidden));
            return;
        }
        sys::LB_CURSOR_HAND => CursorStyle::PointingHand,
        sys::LB_CURSOR_IBEAM => CursorStyle::IBeam,
        sys::LB_CURSOR_VERTICAL_IBEAM => CursorStyle::IBeamCursorForVerticalLayout,
        sys::LB_CURSOR_CROSSHAIR => CursorStyle::Crosshair,
        sys::LB_CURSOR_RESIZE_HORIZONTAL => CursorStyle::ResizeLeftRight,
        sys::LB_CURSOR_RESIZE_VERTICAL => CursorStyle::ResizeUpDown,
        sys::LB_CURSOR_RESIZE_DIAGONAL_TLBR => CursorStyle::ResizeUpLeftDownRight,
        sys::LB_CURSOR_RESIZE_DIAGONAL_BLTR => CursorStyle::ResizeUpRightDownLeft,
        sys::LB_CURSOR_RESIZE_COLUMN => CursorStyle::ResizeColumn,
        sys::LB_CURSOR_RESIZE_ROW => CursorStyle::ResizeRow,
        sys::LB_CURSOR_OPEN_HAND => CursorStyle::OpenHand,
        sys::LB_CURSOR_CLOSED_HAND => CursorStyle::ClosedHand,
        sys::LB_CURSOR_NOT_ALLOWED => CursorStyle::OperationNotAllowed,
        sys::LB_CURSOR_DRAG_COPY => CursorStyle::DragCopy,
        sys::LB_CURSOR_DRAG_LINK => CursorStyle::DragLink,
        _ => CursorStyle::Arrow,
    };
    shared.send(EngineEvent::CursorChanged(tab, PageCursor::Standard(style)));
}

pub(super) unsafe extern "C" fn on_image_cursor_changed(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    bgra: *const u8,
    hotspot_x: i32,
    hotspot_y: i32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    if width == 0 || height == 0 || bgra.is_null() {
        return;
    }
    let image = CursorImage {
        width,
        height,
        // SAFETY: The engine passes an image of `height` rows of `width * 4` bytes.
        bgra: unsafe { copy_pixels(width, height, width as usize * 4, bgra, false) },
        hotspot_x,
        hotspot_y,
    };
    shared.send(EngineEvent::CursorChanged(
        tab,
        PageCursor::Image(Arc::new(image)),
    ));
}

pub(super) unsafe extern "C" fn on_link_hovered(
    context: *mut c_void,
    tab: TabId,
    url: *const c_char,
    url_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, url) = unsafe { (shared(context), string(url, url_length)) };
    shared.send(EngineEvent::LinkHovered(tab, url));
}
