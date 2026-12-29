use super::*;

pub(super) unsafe extern "C" fn on_bookmarks_changed(context: *mut c_void, items: sys::LbString) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, items) = unsafe { (shared(context), lb_string(items)) };
    let json = items.unwrap_or_default();
    match serde_json::from_str(&json) {
        Ok(items) => {
            shared.send(EngineEvent::BookmarksChanged(items));
            shared.send(EngineEvent::BookmarksToSync(json));
        }
        Err(error) => log::error!("Unable to read the bookmarks of the engine: {error}"),
    }
}

pub(super) unsafe extern "C" fn on_bookmark_icon(
    context: *mut c_void,
    hash: sys::LbString,
    png: *const u8,
    png_length: usize,
) {
    // SAFETY: The engine calls back with its context, and a string and a PNG that are valid for the call.
    let (shared, hash, png) = unsafe {
        (
            shared(context),
            lb_string(hash),
            slice_or_empty(png, png_length),
        )
    };
    let png = crate::favicon::shrink_favicon_png(png.to_vec(), crate::favicon::SMALL_FAVICON);
    shared.send(EngineEvent::BookmarkIcon {
        hash: hash.unwrap_or_default().into(),
        icon: Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png)),
    });
}

pub(super) unsafe extern "C" fn on_bookmarks_page_message(
    context: *mut c_void,
    page: u64,
    name: sys::LbString,
    data: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, name, data) = unsafe { (shared(context), lb_string(name), lb_string(data)) };
    let name = name.unwrap_or_default();
    match BookmarksPageMessage::parse(&name, &data.unwrap_or_default()) {
        Ok(message) => shared.send(EngineEvent::BookmarksPage(BookmarksPageId(page), message)),
        Err(error) => log::error!("Unable to read {name:?} of about:bookmarks: {error}"),
    }
}
