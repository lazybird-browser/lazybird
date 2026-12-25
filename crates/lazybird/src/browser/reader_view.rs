//! Reader view shows a page's article alone, as Firefox's does, with Mozilla's Readability. The engine has no reader
//! mode, so scripts in the page find the article and replace the page with it. Reloading the page gives it back.

use gpui::{Context, Hsla, Window};
use serde::Deserialize;

use super::location_bar::ReaderView;
use super::{Browser, ToggleReaderView};
use crate::{engine::TabId, theme::Theme};

const READABILITY: &str = include_str!("readability/Readability.js");
const READERABLE: &str = include_str!("readability/Readability-readerable.js");
const READER_VIEW: &str = include_str!("scripts/reader_view.js");

#[derive(Deserialize)]
struct ReaderResult {
    #[serde(default)]
    readerable: bool,
    #[serde(default)]
    ok: bool,
}

fn check_script() -> String {
    format!(
        "(() => {{\n{READERABLE}\nreturn JSON.stringify({{ readerable: isProbablyReaderable(document) }});\n}})()"
    )
}

fn open_script(theme: Theme) -> String {
    let options = serde_json::json!({ "colors": colors(theme) });
    let reader_view = READER_VIEW.trim_end().trim_end_matches(';');
    format!("({reader_view})((() => {{\n{READABILITY}\nreturn Readability;\n}})(), {options})")
}

fn recolor_script(theme: Theme) -> String {
    format!(
        "window[Symbol.for(\"lazybird.readerView\")]?.setColors({})",
        colors(theme)
    )
}

fn colors(theme: Theme) -> serde_json::Value {
    let css = |color: Hsla| {
        format!(
            "hsla({:.1}, {:.1}%, {:.1}%, {:.3})",
            color.h * 360.,
            color.s * 100.,
            color.l * 100.,
            color.a
        )
    };
    serde_json::json!({
        // The chrome can be see-through. Nothing shows through the page.
        "background": css(Hsla { a: 1., ..theme.chrome }),
        "surface": css(theme.surface),
        "text": css(theme.text),
        "muted": css(theme.muted_text),
        "accent": css(theme.accent),
        "border": css(theme.border),
        "hover": css(theme.hover),
        "selection": css(theme.selection),
        "color-scheme": if theme.is_dark { "dark" } else { "light" },
    })
}

fn can_have_reader_view(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// A link to a part of the page changes the URL but not the page.
pub(super) fn same_page(a: &str, b: &str) -> bool {
    let without_fragment = |url: &str| url.split('#').next().unwrap_or_default().to_owned();
    without_fragment(a) == without_fragment(b)
}

impl Browser {
    pub(super) fn check_reader_view(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.next_script_request += 1;
        let request = self.next_script_request;
        let Some(tab_state) = self.tab_mut(tab) else {
            return;
        };
        if !can_have_reader_view(&tab_state.url) {
            return;
        }
        tab_state.reader_view = ReaderView::Unavailable;
        tab_state.reader_view_request = Some(request);
        engine.evaluate(tab, request, &check_script());
        self.sync_location_bar(cx);
    }

    pub(super) fn reset_reader_view(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(tab) {
            tab.reader_view = ReaderView::Unavailable;
            tab.reader_view_request = None;
        }
        self.sync_location_bar(cx);
    }

    pub(super) fn toggle_reader_view(
        &mut self,
        _: &ToggleReaderView,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(engine), Some(tab)) = (self.engine.clone(), self.active_tab) else {
            return;
        };
        self.next_script_request += 1;
        let request = self.next_script_request;
        let theme = self.theme;
        let Some(tab_state) = self.tab_mut(tab) else {
            return;
        };
        match tab_state.reader_view {
            ReaderView::Available => {
                tab_state.reader_view = ReaderView::Opening;
                tab_state.reader_view_request = Some(request);
                engine.evaluate(tab, request, &open_script(theme));
            }
            ReaderView::Open => {
                tab_state.reader_view = ReaderView::Unavailable;
                tab_state.reader_view_request = None;
                engine.reload(tab);
            }
            ReaderView::Unavailable | ReaderView::Opening => return,
        }
        self.sync_location_bar(cx);
    }

    /// Whether the result answers a script of reader view.
    pub(super) fn reader_view_result(
        &mut self,
        tab: TabId,
        request: u64,
        text: &Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab_state) = self.tab_mut(tab) else {
            return false;
        };
        if tab_state.reader_view_request != Some(request) {
            return false;
        }
        tab_state.reader_view_request = None;
        let result = text
            .as_deref()
            .and_then(|text| serde_json::from_str::<ReaderResult>(text).ok());
        tab_state.reader_view = match (tab_state.reader_view, result) {
            (ReaderView::Opening, Some(ReaderResult { ok: true, .. })) => ReaderView::Open,
            (ReaderView::Opening, _) => ReaderView::Unavailable,
            (
                _,
                Some(ReaderResult {
                    readerable: true, ..
                }),
            ) => ReaderView::Available,
            (_, _) => ReaderView::Unavailable,
        };
        self.sync_location_bar(cx);
        true
    }

    pub(super) fn active_reader_view(&self) -> ReaderView {
        self.active_tab()
            .map_or(ReaderView::Unavailable, |tab| tab.reader_view)
    }

    pub(super) fn recolor_reader_views(&mut self) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let script = recolor_script(self.theme);
        let open: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.reader_view == ReaderView::Open)
            .map(|tab| tab.id)
            .collect();
        for tab in open {
            self.next_script_request += 1;
            engine.evaluate(tab, self.next_script_request, &script);
        }
    }
}
