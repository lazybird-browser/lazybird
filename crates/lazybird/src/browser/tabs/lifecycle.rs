//! Opens, activates and closes the tabs of a window.

use gpui::{Context, Window};

use crate::browser::{
    Browser, DEFAULT_PAGE_SIZE, EngineState, OpenTab, Tab, TabPlacement, new_tab_page,
};
use crate::{engine::TabId, hub::Hub};

impl Browser {
    pub(in crate::browser) fn tab_index(&self, tab: TabId) -> Option<usize> {
        self.tabs.iter().position(|candidate| candidate.id == tab)
    }

    pub(in crate::browser) fn tab_mut(&mut self, tab: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|candidate| candidate.id == tab)
    }

    pub(in crate::browser) fn active_tab(&self) -> Option<&Tab> {
        let active_tab = self.active_tab?;
        self.tabs.iter().find(|tab| tab.id == active_tab)
    }

    pub(in crate::browser) fn open_tab(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab_with(text, OpenTab::default(), window, cx);
    }

    pub(in crate::browser) fn open_tab_with(
        &mut self,
        text: &str,
        options: OpenTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let engine = self.engine.clone()?;
        if !matches!(self.engine_state, EngineState::Running) {
            return None;
        }

        let (size, scale_factor) = self
            .page_state
            .borrow()
            .last_size()
            .unwrap_or((DEFAULT_PAGE_SIZE, window.scale_factor()));
        let tab = engine.allocate_tab_id();
        let activate = !options.background || self.active_tab.is_none();
        if let Some(closed_tab) = options.closed_tab {
            engine.restore_closed_tab_history(closed_tab, tab);
        }
        if let Some(source) = options.copied_tab {
            engine.copy_tab(source, tab);
        }
        let history_key = self.give_history_key(tab, options.history_key);
        engine.create_tab(
            tab,
            self.window_id,
            text,
            options.destination_kind,
            size,
            scale_factor,
            activate,
        );
        if options.pinned {
            engine.set_tab_pinned(tab, true);
        }

        let mut new_tab = Tab::new(tab);
        // The engine opens the new tab page for an empty location. The page shows before the engine reports its URL.
        if text.is_empty() {
            new_tab.url = self.new_tab_url(cx);
        }
        new_tab.pinned = options.pinned;
        new_tab.history_key = history_key;
        let group = options.group.filter(|group| self.group(*group).is_some());
        new_tab.group = group;
        let pinned_count = self.pinned_count();
        let after = match (group, options.placement) {
            (Some(group), _) => self.tabs.iter().rposition(|tab| tab.group == Some(group)),
            (None, TabPlacement::After(after)) => self.tab_index(after),
            (None, TabPlacement::Start | TabPlacement::End) => None,
        };
        let index = match (after, options.placement) {
            (Some(index), _) => index + 1,
            (None, TabPlacement::Start) => 0,
            (None, _) if options.pinned => pinned_count,
            (None, _) => self.tabs.len(),
        };
        // Pinned tabs must stay before the other tabs.
        let index = if options.pinned {
            index.min(pinned_count)
        } else {
            index.max(pinned_count)
        };
        self.tabs.insert(index, new_tab);
        if !activate {
            cx.notify();
            return Some(tab);
        }
        self.activate_tab(tab, window, cx);

        // A new tab without a location is for typing a location.
        if text.is_empty() {
            self.focus_location_bar(window, cx);
        } else {
            window.focus(&self.page_focus, cx);
        }
        Some(tab)
    }

    /// Brings the window to the front with the tab, as when the user leaves the tab's picture-in-picture window or clicks
    /// a notification of the tab's page.
    pub fn show_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        // The picture-in-picture window and a notification, which ask for this, don't make the app active.
        cx.activate(true);
        window.activate_window();
        self.activate_tab(tab, window, cx);
    }

    pub(in crate::browser) fn activate_tab(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab == Some(tab) {
            return;
        }
        // The site settings panel and the screenshot belong to the tab that was active.
        self.close_site_settings(cx);
        self.close_screenshot(window, cx);
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if self.show_hidden_split(tab, window, cx) {
            return;
        }
        // A tab outside the split shows alone, and the split waits until one of its tabs shows again.
        if self
            .split
            .as_ref()
            .is_some_and(|split| !split.contains(tab))
        {
            self.hide_split(window, cx);
        }

        self.close_page_popup(cx);
        self.close_find_bar(window, cx);
        self.end_composition();
        self.hovered_tab = None;
        let main_pane_tab = self.main_pane_tab();
        if let Some(previous) = self.active_tab.take() {
            // The tab's preview then shows the page as the tab showed it last.
            engine.request_preview(previous);
            self.previous_active_tabs.retain(|other| *other != previous);
            self.previous_active_tabs.push(previous);
            // Both tabs of a split stay shown.
            if !self.is_split(previous) {
                engine.set_tab_active(previous, false);
                let frame = self.tab_mut(previous).and_then(|tab| tab.frame.take());
                if let Some((image, _)) = frame {
                    cx.drop_image(image, Some(window));
                }
            }
        }

        self.active_tab = Some(tab);
        if !self.load_tab(tab, true, window) {
            engine.set_tab_active(tab, true);
        }
        // The main page view shows the left tab of a split, also when the right tab is active.
        if self.main_pane_tab() != main_pane_tab || main_pane_tab.is_none() {
            let cursor = self
                .tabs
                .iter()
                .find(|other| Some(other.id) == self.main_pane_tab())
                .map(|tab| tab.cursor.clone());
            if let Some(page_view) = &self.page_view {
                page_view.set_tab(self.main_pane_tab());
                page_view.set_cursor(&cursor.unwrap_or_default());
            }
            self.page_state.borrow_mut().forget_reported_size();
        }
        if self.active_pane_focus().is_focused(window) {
            engine.set_tab_focused(tab, true);
        }
        self.permission_prompt_shown(tab, cx);
        self.passkey_prompt_shown(tab, cx);
        self.external_url_confirmation_shown(tab, cx);

        self.show_active_tab_address(window, cx);
        self.sync_location_bar(cx);
        if self.active_tab_shows_new_tab_page() {
            self.new_tab_page_shown(window, cx);
        }
        cx.notify();
    }

    /// The page cannot ask the user to stay. `close_tab` lets it ask.
    pub(in crate::browser) fn close_tab_without_asking(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let history = self.remember_closed_tab(tab, cx);
        if let Some(engine) = &self.engine {
            engine.close_tab(tab, history);
        }
        // The engine answers with `TabClosed`. Then `remove_tab` does not find the tab and does nothing.
        self.remove_tab(tab, window, cx);
    }

    pub(in crate::browser) fn remove_tab(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tab_index(tab) else {
            return;
        };
        if self
            .site_settings
            .as_ref()
            .is_some_and(|panel| panel.tab() == tab)
        {
            self.close_site_settings(cx);
        }
        self.close_screenshot_of(tab, window, cx);
        self.file_pickers.remove(&tab);
        let removed = self.tabs.remove(index);
        self.prune_groups();
        self.previous_active_tabs.retain(|other| *other != tab);
        self.hidden_splits.retain(|split| !split.contains(tab));
        // Closing either tab of a split ends the split. The other tab stays shown if it was the active tab.
        if self.split.as_ref().is_some_and(|split| split.contains(tab)) {
            self.split = None;
            if let Some(engine) = &self.engine {
                engine.set_split_tab(self.window_id, None);
                if let Some(active) = self.active_tab.filter(|active| *active != tab) {
                    engine.set_tab_active(active, true);
                    if let Some(page_view) = &self.page_view {
                        page_view.set_tab(Some(active));
                    }
                    self.page_state.borrow_mut().forget_reported_size();
                }
            }
            if let Some(view) = self.split_pane.as_ref().and_then(|pane| pane.view.as_ref()) {
                view.set_tab(None);
            }
        }
        if self
            .find_bar
            .as_ref()
            .is_some_and(|bar| bar.tab_id() == tab)
        {
            self.find_bar = None;
        }
        if self
            .hovered_tab
            .as_ref()
            .is_some_and(|hovered| hovered.tab_id() == tab)
        {
            self.hovered_tab = None;
        }
        for image in removed
            .frame
            .map(|(image, _)| image)
            .into_iter()
            .chain(removed.favicon)
            .chain(removed.preview)
        {
            cx.drop_image(image, Some(window));
        }

        if self.active_tab == Some(tab) {
            self.close_page_popup(cx);
            self.active_tab = None;
            // The tab that an extension chose becomes active, unless it moved to another window. Otherwise, it is the
            // tab below the closed tab, or at the end of the list, the tab above it.
            let next = self
                .tabs
                .iter()
                .find(|tab| Some(tab.id) == removed.successor)
                .or_else(|| self.tabs.get(index))
                .or_else(|| self.tabs.last())
                .map(|tab| tab.id);
            match next {
                Some(next) => self.activate_tab(next, window, cx),
                None => {
                    if let Some(page_view) = &self.page_view {
                        page_view.set_tab(None);
                    }
                    self.location_bar.update(cx, |location_bar, cx| {
                        location_bar.set_url("", Default::default(), window, cx)
                    })
                }
            }
        }
        self.forget_tab_to_close(tab, window, cx);
        // A window closes when its last tab closes, unless it is the only window.
        if self.tabs.is_empty() && Hub::global(cx).window_count() > 1 {
            window.remove_window();
        }
        cx.notify();
    }

    pub(in crate::browser) fn cycle_tabs(
        &mut self,
        offset: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.active_tab.and_then(|tab| self.tab_index(tab)) else {
            return;
        };
        let count = self.tabs.len() as isize;
        let next = (index as isize + offset).rem_euclid(count) as usize;
        let next = self.tabs[next].id;
        self.activate_tab(next, window, cx);
        self.focus_active_tab(window, cx);
    }

    pub(in crate::browser) fn active_tab_is_new_tab_page(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| new_tab_page::is_new_tab_page(&tab.url))
    }
}
