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
        .map(|page| HistoryPage {
            // SAFETY: The strings and the favicon of the page are valid for the call.
            url: unsafe { lb_string(page.url) }.unwrap_or_default(),
            site_key: unsafe { lb_string(page.site_key) }.unwrap_or_default(),
            title: unsafe { lb_string(page.title) }.unwrap_or_default(),
            favicon_png: (!page.favicon_png.is_null() && page.favicon_png_length > 0).then(|| {
                // SAFETY: The favicon is `favicon_png_length` bytes.
                unsafe { slice::from_raw_parts(page.favicon_png, page.favicon_png_length) }.to_vec()
            }),
        })
        .collect();
    shared.send(EngineEvent::TopSites(pages));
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
