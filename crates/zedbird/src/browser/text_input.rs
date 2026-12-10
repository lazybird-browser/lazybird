//! Text from the system's input methods into the page: what an input method composes, as for Japanese or Chinese, and
//! the accents of dead keys. While the page has the keyboard, the page area takes the window's text input, and hands the
//! page's focused field what the input method marks and commits. Keys that type text themselves go to the page as keys.

use std::ops::Range;

use gpui::{App, Bounds, Context, EntityInputHandler, Pixels, UTF16Selection, Window, px, size};

use super::Browser;
use crate::engine::{InputMethodState, TabId};

impl Browser {
    /// The tab whose focused field takes text from an input method, if the page has the keyboard.
    fn input_method_tab(&self, window: &Window, cx: &App) -> Option<TabId> {
        let tab = self.active_tab()?;
        (tab.input_method.enabled && self.active_pane_focus(cx).is_focused(window))
            .then_some(tab.id)
    }

    pub(super) fn input_method_state_changed(&mut self, tab: TabId, state: InputMethodState) {
        if let Some(tab) = self.tab_mut(tab) {
            tab.input_method = state;
        }
        // A field that no longer takes text ends what was composed in it.
        if !state.enabled
            && self
                .marked_text
                .as_ref()
                .is_some_and(|(marked, _)| *marked == tab)
        {
            self.marked_text = None;
        }
    }

    /// Whether an input method composes text, which has the keys until it settles.
    pub(super) fn is_composing(&self) -> bool {
        self.marked_text.is_some()
    }

    /// Ends what an input method composed, keeping it, as when the user switches to another tab.
    pub(super) fn end_composition(&mut self) {
        if let (Some((tab, _)), Some(engine)) = (self.marked_text.take(), &self.engine) {
            engine.unmark_text(tab);
        }
    }
}

/// Whether what GPUI says a key types is a dead key's accent, which types nothing until the next key. GPUI has the
/// keyboard layout follow a dead key with a space for it, which a dead key held with Option leaves after the accent.
pub(super) fn is_dead_key_text(text: &str) -> bool {
    text.chars().count() > 1 && text.ends_with(['\u{a0}', ' '])
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

impl EntityInputHandler for Browser {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (_, text) = self.marked_text.as_ref()?;
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let start = range.start.min(utf16.len());
        let end = range.end.clamp(start, utf16.len());
        *adjusted_range = Some(start..end);
        Some(String::from_utf16_lossy(&utf16[start..end]))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        self.input_method_tab(window, cx)?;
        // Ladybird does not say what the field holds, only what is composed, after which the caret is.
        let end = self
            .marked_text
            .as_ref()
            .map_or(0, |(_, text)| utf16_len(text));
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_text
            .as_ref()
            .map(|(_, text)| 0..utf16_len(text))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        log::debug!("The input method ends its composition");
        self.end_composition();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::debug!("The input method commits {text:?}");
        let marked = self.marked_text.take().map(|(tab, _)| tab);
        let Some(tab) = marked.or_else(|| self.input_method_tab(window, cx)) else {
            return;
        };
        if let Some(engine) = &self.engine {
            engine.commit_text(tab, text);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::debug!("The input method marks {text:?}");
        let marked = self.marked_text.as_ref().map(|(tab, _)| *tab);
        let Some(tab) = marked.or_else(|| self.input_method_tab(window, cx)) else {
            return;
        };
        if let Some(engine) = &self.engine {
            engine.set_marked_text(tab, text);
        }
        self.marked_text = (!text.is_empty()).then(|| (tab, text.to_owned()));
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The input method's candidates go next to the caret.
        let [x, y, width, height] = self.active_tab()?.input_method.caret?;
        let state = self.page_state.borrow();
        let origin = state.to_window(x as f32, y as f32)?;
        let (_, scale_factor) = state.last_size()?;
        Some(Bounds::new(
            origin,
            size(
                px(width.max(1) as f32 / scale_factor),
                px(height.max(1) as f32 / scale_factor),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn accepts_text_input(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.input_method_tab(window, cx).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::is_dead_key_text;

    #[test]
    fn dead_keys_are_told_from_keys_that_type() {
        assert!(is_dead_key_text("\u{b4}\u{a0}"));
        assert!(is_dead_key_text("`\u{a0}"));
        assert!(!is_dead_key_text("e"));
        assert!(!is_dead_key_text(" "));
        assert!(!is_dead_key_text("\u{e9}"));
    }
}
