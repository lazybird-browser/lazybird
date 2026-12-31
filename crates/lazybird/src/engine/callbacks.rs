mod accessibility;
mod bookmarks;
mod downloads;
mod extensions;
mod history;
mod location_bar;
mod menus;
mod page;
mod passkeys;
mod picture_in_picture;
mod prompts;
mod settings;
mod windows;

use accessibility::*;
use bookmarks::*;
use downloads::*;
use extensions::*;
use history::*;
use location_bar::*;
use menus::*;
use page::*;
use passkeys::*;
use picture_in_picture::*;
use prompts::*;
use settings::*;
use windows::*;

pub(super) use location_bar::suggestions_from_bridge;

use super::*;

pub(super) fn callbacks(context: *mut c_void) -> sys::LbCallbacks {
    sys::LbCallbacks {
        context,
        ready: on_ready,
        tab_opened: on_tab_opened,
        tab_closed: on_tab_closed,
        title_changed: on_title_changed,
        url_changed: on_url_changed,
        loading_changed: on_loading_changed,
        navigation_changed: on_navigation_changed,
        frame: on_frame,
        favicon_changed: on_favicon_changed,
        cursor_changed: on_cursor_changed,
        link_hovered: on_link_hovered,
        remote_layer_changed: on_remote_layer_changed,
        context_menu: on_context_menu,
        select_dropdown: on_select_dropdown,
        select_dropdown_closed: on_select_dropdown_closed,
        choose_save_path: on_choose_save_path,
        download_finished: on_download_finished,
        error: on_error,
        appearance_settings_changed: on_appearance_settings_changed,
        dialog: on_dialog,
        file_picker: on_file_picker,
        date_picker: on_date_picker,
        color_picker: on_color_picker,
        suggestions: on_suggestions,
        top_sites: on_top_sites,
        choose_extension_file: on_choose_extension_file,
        extension_prompt: on_extension_prompt,
        notice: on_notice,
        tab_settings_changed: on_tab_settings_changed,
        swipe_available: on_swipe_available,
        find_result: on_find_result,
        script_result: on_script_result,
        download_changed: on_download_changed,
        download_removed: on_download_removed,
        permission_prompt: on_permission_prompt,
        permission_prompt_cancelled: on_permission_prompt_cancelled,
        input_method_state: on_input_method_state,
        zoom_changed: on_zoom_changed,
        validation_message: on_validation_message,
        tooltip_changed: on_tooltip_changed,
        tab_indicators_changed: on_tab_indicators_changed,
        external_url_confirmation: on_external_url_confirmation,
        paste_confirmation: on_paste_confirmation,
        paste_confirmation_cancelled: on_paste_confirmation_cancelled,
        devtools_changed: on_devtools_changed,
        passkey_prompt: on_passkey_prompt,
        passkey_phone_state: on_passkey_phone_state,
        passkey_prompt_dismissed: on_passkey_prompt_dismissed,
        site_settings: on_site_settings,
        screenshot: on_screenshot,
        tab_discarded: on_tab_discarded,
        open_downloaded_file: on_open_downloaded_file,
        read_clipboard: on_read_clipboard,
        write_clipboard: on_write_clipboard,
        image_cursor_changed: on_image_cursor_changed,
        tab_preview: on_tab_preview,
        extension_actions_changed: on_extension_actions_changed,
        extension_popup: on_extension_popup,
        window_request: on_window_request,
        page_background_changed: on_page_background_changed,
        picture_in_picture: on_picture_in_picture,
        session_history: on_session_history,
        show_tab: on_show_tab,
        display_sharing_changed: on_display_sharing_changed,
        new_tab_page_changed: on_new_tab_page_changed,
        activate_tab: on_activate_tab,
        authentication: on_authentication,
        authentication_cancelled: on_authentication_cancelled,
        dictionary_lookup: on_dictionary_lookup,
        pointer_lock_changed: on_pointer_lock_changed,
        extension_sidebar_opened: on_extension_sidebar_opened,
        extension_sidebar_visibility: on_extension_sidebar_visibility,
        extension_sidebar_closed: on_extension_sidebar_closed,
        extension_sidebars_changed: on_extension_sidebars_changed,
        accessibility_tree: on_accessibility_tree,
        accessibility_focus: on_accessibility_focus,
        accessibility_announcement: on_accessibility_announcement,
        welcome_settings_changed: on_welcome_settings_changed,
        page_crash_changed: on_page_crash_changed,
        bookmarks_changed: on_bookmarks_changed,
        bookmark_icon: on_bookmark_icon,
        bookmarks_page_message: on_bookmarks_page_message,
        question_withdrawn: on_question_withdrawn,
        close_answered: on_close_answered,
        tab_successor_changed: on_tab_successor_changed,
        extension_menu_changed: on_extension_menu_changed,
        extension_permission_prompt_withdrawn: on_extension_permission_prompt_withdrawn,
        history_pages: on_history_pages,
        history_removed: on_history_removed,
        site_details: on_site_details,
        reopen_closed_session: on_reopen_closed_session,
        forget_closed_session: on_forget_closed_session,
        extension_colors_changed: on_extension_colors_changed,
        extension_keywords_changed: on_extension_keywords_changed,
        extension_suggestions: on_extension_suggestions,
        extension_menu_icons_changed: on_extension_menu_icons_changed,
    }
}

/// # Safety
///
/// When `items` is not null, it points to `count` valid items.
unsafe fn slice_or_empty<'a, T>(items: *const T, count: usize) -> &'a [T] {
    if items.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: The caller passes valid items.
        unsafe { slice::from_raw_parts(items, count) }
    }
}

unsafe extern "C" fn on_notice(context: *mut c_void, title: sys::LbString, text: sys::LbString) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, title, text) = unsafe { (shared(context), lb_string(title), lb_string(text)) };
    shared.send(EngineEvent::Notice {
        title: title.unwrap_or_default(),
        text: text.unwrap_or_default(),
    });
}

/// # Safety
///
/// `context` must be the pointer to [`Shared`] that [`Engine::start`] passed to the engine.
unsafe fn shared<'a>(context: *mut c_void) -> &'a Shared {
    // SAFETY: The caller passes the context that the engine started with. The context outlives the engine.
    unsafe { &*(context as *const Shared) }
}

/// # Safety
///
/// `characters` must point to `length` bytes, or be null.
unsafe fn string(characters: *const c_char, length: usize) -> Option<String> {
    if characters.is_null() {
        return None;
    }
    // SAFETY: The caller passes `length` valid bytes.
    let bytes = unsafe { slice::from_raw_parts(characters.cast::<u8>(), length) };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// # Safety
///
/// `bgra` must point to `height` rows of at least `width * 4` bytes, `stride` bytes apart.
unsafe fn copy_pixels(
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
) -> Vec<u8> {
    let row_length = width as usize * 4;
    let height = height as usize;
    let mut pixels = Vec::with_capacity(row_length * height);
    if stride == row_length {
        // SAFETY: The rows are contiguous, so the whole image is `row_length * height` bytes.
        pixels.extend_from_slice(unsafe { slice::from_raw_parts(bgra, row_length * height) });
    } else {
        for row in 0..height {
            // SAFETY: Each row starts `stride` bytes after the row before it. Each row holds `row_length` bytes.
            pixels.extend_from_slice(unsafe {
                slice::from_raw_parts(bgra.add(row * stride), row_length)
            });
        }
    }
    if opaque {
        // SAFETY: Any four bytes are a valid u32.
        let (head, words, tail) = unsafe { pixels.align_to_mut::<u32>() };
        debug_assert!(
            head.is_empty() && tail.is_empty(),
            "a Vec<u8> of pixels is aligned for u32"
        );
        for word in words {
            *word |= u32::from_le_bytes([0, 0, 0, 0xff]);
        }
    }
    pixels
}

unsafe extern "C" fn on_ready(
    context: *mut c_void,
    ok: bool,
    error: *const c_char,
    error_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, error) = unsafe { (shared(context), string(error, error_length)) };
    let result = if ok {
        Ok(())
    } else {
        Err(error.unwrap_or_else(|| "unknown error".into()))
    };
    shared.send(EngineEvent::Ready(result));
}

unsafe extern "C" fn on_read_clipboard(context: *mut c_void, request: u64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ReadClipboard(request));
}

unsafe extern "C" fn on_write_clipboard(
    context: *mut c_void,
    data: *const u8,
    length: usize,
    is_png: bool,
    web_custom_data: *const u8,
    web_custom_data_length: usize,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let data = if data.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `length` bytes at `data`, valid for the call.
        unsafe { slice::from_raw_parts(data, length) }
    };
    shared.send(EngineEvent::WriteClipboard(if is_png {
        ClipboardContent::Png(data.to_vec())
    } else {
        ClipboardContent::Text {
            text: String::from_utf8_lossy(data).into_owned(),
            web_custom_data: (!web_custom_data.is_null()).then(|| {
                // SAFETY: The engine passes this many bytes, valid for the call.
                unsafe { slice::from_raw_parts(web_custom_data, web_custom_data_length) }.to_vec()
            }),
        }
    }));
}

/// # Safety
///
/// The characters of the string must be `length` valid bytes, or null.
pub(super) unsafe fn lb_string(string: sys::LbString) -> Option<String> {
    // SAFETY: The caller passes a valid string.
    unsafe { self::string(string.characters, string.length) }
}

unsafe extern "C" fn on_error(context: *mut c_void, message: *const c_char, message_length: usize) {
    // SAFETY: The engine calls back with its context and a valid string.
    let (shared, message) = unsafe { (shared(context), string(message, message_length)) };
    shared.send(EngineEvent::Error(message.unwrap_or_default()));
}
