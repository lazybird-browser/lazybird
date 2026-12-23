use gpui::{Pixels, Point, Window, prelude::*};

use super::Browser;
use crate::engine::{DictionaryLookup, TabId};

pub(super) struct ShownDefinition {
    pub(super) tab: TabId,
    pub(super) lookup: DictionaryLookup,
    /// In window coordinates.
    pub(super) position: Point<Pixels>,
}

impl Browser {
    pub(super) fn show_definition(
        &mut self,
        tab: TabId,
        lookup: DictionaryLookup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.active_tab == Some(tab)
            || self.is_split(tab)
            || self.extension_popup_tab() == Some(tab)
            || self.shown_extension_sidebar_tab() == Some(tab);
        if !shown {
            return;
        }
        let (x, y) = lookup.position;
        let Some(position) = self.page_to_window(tab, x, y) else {
            return;
        };
        if !cx.is_test() {
            crate::definition_popover::show(window, &lookup.text, lookup.font.as_ref(), position);
        }
        self.shown_definition = Some(ShownDefinition {
            tab,
            lookup,
            position,
        });
    }
}
