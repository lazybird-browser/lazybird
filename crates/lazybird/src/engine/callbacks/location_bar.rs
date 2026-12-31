use super::*;

pub(super) unsafe extern "C" fn on_top_sites(
    context: *mut c_void,
    _request_id: u64,
    pages: *const sys::LbPage,
    page_count: usize,
) {
    // SAFETY: The engine calls back with its context and `page_count` pages that are valid for the call.
    let (shared, pages) = unsafe {
        (
            shared(context),
            if pages.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(pages, page_count)
            },
        )
    };
    let pages = pages
        .iter()
        // SAFETY: The strings and the favicon of the page are valid for the call.
        .map(|page| unsafe { history_page(page) })
        .collect();
    shared.send(EngineEvent::TopSites(pages));
}

/// # Safety
///
/// The strings and the favicon of the page must be valid.
unsafe fn history_page(page: &sys::LbPage) -> HistoryPage {
    // SAFETY: The caller passes a valid page. The favicon is `favicon_png_length` bytes.
    unsafe {
        HistoryPage {
            url: lb_string(page.url).unwrap_or_default(),
            site_key: lb_string(page.site_key).unwrap_or_default(),
            title: lb_string(page.title).unwrap_or_default(),
            favicon_png: (!page.favicon_png.is_null() && page.favicon_png_length > 0)
                .then(|| slice::from_raw_parts(page.favicon_png, page.favicon_png_length).to_vec()),
        }
    }
}

pub(super) unsafe extern "C" fn on_site_details(
    context: *mut c_void,
    address: sys::LbString,
    page: *const sys::LbPage,
) {
    // SAFETY: The engine calls back with its context, a valid string, and a page that is null or valid for the call.
    let (shared, address, page) = unsafe {
        (
            shared(context),
            lb_string(address).unwrap_or_default(),
            page.as_ref().map(|page| history_page(page)),
        )
    };
    shared.send(EngineEvent::SiteDetails { address, page });
}

pub(super) unsafe extern "C" fn on_suggestions(
    context: *mut c_void,
    query: u64,
    suggestions: *const sys::LbSuggestion,
    suggestion_count: usize,
    is_final: bool,
) {
    // SAFETY: The engine calls back with its context and `suggestion_count` suggestions that are valid for the call.
    let (shared, suggestions) = unsafe {
        (
            shared(context),
            suggestions_from_bridge(suggestions, suggestion_count, |png| {
                crate::favicon::shrink_favicon_png(png.to_vec(), crate::favicon::SMALL_FAVICON)
            }),
        )
    };
    shared.send(EngineEvent::Suggestions {
        query,
        suggestions,
        is_final,
    });
}

/// # Safety
///
/// `suggestions` are `suggestion_count` suggestions that are valid for the call, or null.
pub(in crate::engine) unsafe fn suggestions_from_bridge(
    suggestions: *const sys::LbSuggestion,
    suggestion_count: usize,
    favicon_from_png: impl Fn(&[u8]) -> Vec<u8>,
) -> Vec<Suggestion> {
    let suggestions = if suggestions.is_null() {
        &[][..]
    } else {
        // SAFETY: The caller passes `suggestion_count` suggestions.
        unsafe { slice::from_raw_parts(suggestions, suggestion_count) }
    };
    suggestions
        .iter()
        .map(|suggestion| {
            // SAFETY: The strings of the suggestion are valid for the call.
            let string = |string| unsafe { lb_string(string) }.filter(|string| !string.is_empty());
            Suggestion {
                kind: SuggestionKind::from_code(suggestion.kind),
                text: string(suggestion.text).unwrap_or_default(),
                display_text: string(suggestion.display_text).unwrap_or_default(),
                title: string(suggestion.title),
                subtitle: string(suggestion.subtitle),
                can_be_inline_completed: suggestion.can_be_inline_completed,
                can_be_automatically_selected: suggestion.can_be_automatically_selected,
                is_verbatim: suggestion.is_verbatim,
                is_visited_host: suggestion.is_visited_host,
                relevance: suggestion.relevance,
                favicon: (!suggestion.favicon_png.is_null() && suggestion.favicon_png_length > 0)
                    .then(|| {
                        // SAFETY: The favicon is `favicon_png_length` bytes, valid for the call.
                        let png = unsafe {
                            slice::from_raw_parts(
                                suggestion.favicon_png,
                                suggestion.favicon_png_length,
                            )
                        };
                        Arc::new(gpui::Image::from_bytes(
                            gpui::ImageFormat::PNG,
                            favicon_from_png(png),
                        ))
                    }),
            }
        })
        .collect()
}

pub(super) unsafe extern "C" fn on_extension_keywords_changed(
    context: *mut c_void,
    keywords: *const sys::LbExtensionKeyword,
    keyword_count: usize,
) {
    // SAFETY: The engine calls back with its context and `keyword_count` keywords that are valid for the call.
    let (shared, keywords) = unsafe { (shared(context), slice_or_empty(keywords, keyword_count)) };
    // SAFETY: The strings of the keywords are valid for the call.
    let string = |string| unsafe { lb_string(string) }.unwrap_or_default();
    let keywords = keywords
        .iter()
        .map(|keyword| ExtensionKeyword {
            extension_load: keyword.extension_load,
            keyword: string(keyword.keyword),
            description: string(keyword.description),
            runs_in_private_windows: keyword.runs_in_private_windows,
        })
        .collect();
    shared.send(EngineEvent::ExtensionKeywords(keywords));
}

pub(super) unsafe extern "C" fn on_extension_suggestions(
    context: *mut c_void,
    tab: TabId,
    extension_load: u64,
    query: u64,
    suggestions: *const sys::LbExtensionSuggestion,
    suggestion_count: usize,
) {
    // SAFETY: The engine calls back with its context and `suggestion_count` suggestions that are valid for the call.
    let (shared, suggestions) = unsafe {
        (
            shared(context),
            slice_or_empty(suggestions, suggestion_count),
        )
    };
    // SAFETY: The strings of the suggestions are valid for the call.
    let string = |string| unsafe { lb_string(string) }.unwrap_or_default();
    let suggestions = suggestions
        .iter()
        .map(|suggestion| ExtensionSuggestion {
            id: suggestion.id,
            content: string(suggestion.content),
            description: string(suggestion.description),
            is_deletable: suggestion.is_deletable,
        })
        .collect();
    shared.send(EngineEvent::ExtensionSuggestions {
        tab,
        extension_load,
        query,
        suggestions,
    });
}
