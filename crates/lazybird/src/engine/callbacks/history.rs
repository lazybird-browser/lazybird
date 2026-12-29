use super::*;

pub(super) unsafe extern "C" fn on_history_pages(
    context: *mut c_void,
    query: u64,
    pages: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, pages) = unsafe { (shared(context), lb_string(pages)) };
    match serde_json::from_str(&pages.unwrap_or_default()) {
        Ok(pages) => shared.send(EngineEvent::HistoryPages { query, pages }),
        Err(error) => log::error!("Unable to read the history of the engine: {error}"),
    }
}

pub(super) unsafe extern "C" fn on_history_removed(
    context: *mut c_void,
    urls: sys::LbString,
    cleared: bool,
    since: i64,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, urls) = unsafe { (shared(context), lb_string(urls)) };
    match serde_json::from_str(&urls.unwrap_or_default()) {
        Ok(urls) => shared.send(EngineEvent::HistoryRemoved {
            urls,
            cleared_since: cleared.then_some(since),
        }),
        Err(error) => log::error!("Unable to read the pages removed from the history: {error}"),
    }
}
