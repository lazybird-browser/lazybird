use gpui::{ClipboardItem, ClipboardKind, Window, prelude::*};

use super::{
    Browser, CloseDevTools, CloseTab, CopySystemInfo, FocusLocation, GoBack, GoForward, NewTab,
    NextTab, OpenDevTools, OpenLadybirdWebsite, OpenSettings, PreviousTab, Reload,
    ReloadWithoutCache, ReportIssue, ResetZoom, ShowDownloads, ShowExtensions, ShowHistory, Stop,
    ToggleBookmarksBar, ToggleSidebar, ViewSource, ZoomIn, ZoomOut,
};
use crate::engine::{ShowBookmarksBar, Zoom};

impl Browser {
    /// The new tab joins the active tab's group.
    pub(super) fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        let group = self
            .active_tab
            .and_then(|tab| self.tab_index(tab))
            .and_then(|index| self.tabs[index].group);
        match group {
            Some(group) => self.new_tab_in_group(group, window, cx),
            None => self.open_tab("", window, cx),
        }
    }

    /// On Linux, a middle click pastes the text that is selected in any application. So the new tab goes there.
    pub(super) fn new_tab_with_selected_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = std::cfg_select! {
            target_os = "linux" => cx
                .read_clipboard(ClipboardKind::Primary)
                .and_then(|item| item.text())
                .map(|text| super::location_bar::on_one_line(&text))
                .unwrap_or_default(),
            _ => String::new(),
        };
        if text.is_empty() {
            self.new_tab(&NewTab, window, cx);
        } else {
            self.open_tab(&text, window, cx);
        }
    }

    pub(super) fn close_active_tab(
        &mut self,
        _: &CloseTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.active_tab {
            // A pinned tab closes only after the user unpins it.
            Some(tab) if self.tab_is_pinned(tab) => {}
            Some(tab) => self.close_tab(tab, window, cx),
            None => window.remove_window(),
        }
    }

    pub(super) fn focus_location(
        &mut self,
        _: &FocusLocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_location_bar(window, cx);
    }

    pub(super) fn reload(&mut self, _: &Reload, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.reload(tab));
    }

    pub(super) fn reload_without_cache(
        &mut self,
        _: &ReloadWithoutCache,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.with_active_tab(|engine, tab| engine.reload_without_cache(tab));
    }

    pub(super) fn stop(&mut self, _: &Stop, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.stop(tab));
    }

    pub(super) fn go_back(&mut self, _: &GoBack, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.go_back(tab));
    }

    pub(super) fn go_forward(&mut self, _: &GoForward, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.go_forward(tab));
    }

    pub(super) fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.zoom(tab, Zoom::In));
    }

    pub(super) fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.zoom(tab, Zoom::Out));
    }

    pub(super) fn reset_zoom(&mut self, _: &ResetZoom, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.zoom(tab, Zoom::Reset));
    }

    /// `index` counts from 0. `None` selects the last tab.
    pub(super) fn select_tab_at(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match index {
            Some(index) => self.tabs.get(index),
            None => self.tabs.last(),
        };
        if let Some(tab) = tab.map(|tab| tab.id) {
            self.activate_tab(tab, window, cx);
            self.focus_active_tab(window, cx);
        }
    }

    pub(super) fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tabs(1, window, cx);
    }

    pub(super) fn previous_tab(
        &mut self,
        _: &PreviousTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cycle_tabs(-1, window, cx);
    }

    pub(super) fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.expanded = !self.sidebar.expanded;
        self.sidebar.toggles += 1;
        self.sidebar.peek = false;
        self.sidebar.peek_task = None;
        self.save_ui_state(cx);
        cx.notify();
    }

    pub(super) fn toggle_bookmarks_bar(
        &mut self,
        _: &ToggleBookmarksBar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let show = if self.appearance_settings.show_bookmarks_bar == ShowBookmarksBar::Never {
            ShowBookmarksBar::Always
        } else {
            ShowBookmarksBar::Never
        };
        self.set_show_bookmarks_bar(show);
        cx.notify();
    }

    pub(super) fn open_ladybird_website(
        &mut self,
        _: &OpenLadybirdWebsite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab("https://ladybird.org", window, cx);
    }

    pub(super) fn copy_system_info(
        &mut self,
        _: &CopySystemInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let info = crate::system_info::system_info(window, cx);
        cx.write_clipboard(ClipboardKind::Standard, ClipboardItem::new_string(info));
        self.show_notice("Copied the system info", None, window, cx);
    }

    pub(super) fn report_issue(
        &mut self,
        _: &ReportIssue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab(
            "https://github.com/lazybird-browser/lazybird/issues/new/choose",
            window,
            cx,
        );
    }

    pub(super) fn open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_browser_page("about:settings", window, cx);
    }

    pub(super) fn view_source(&mut self, _: &ViewSource, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.view_source(tab));
    }

    pub(super) fn open_devtools(
        &mut self,
        _: &OpenDevTools,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if let Some(engine) = &self.engine {
            engine.open_devtools();
        }
    }

    pub(super) fn close_devtools(
        &mut self,
        _: &CloseDevTools,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if let Some(engine) = &self.engine {
            engine.close_devtools();
        }
    }

    pub(super) fn show_history(
        &mut self,
        _: &ShowHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_browser_page("about:history", window, cx);
    }

    pub(super) fn show_extensions(
        &mut self,
        _: &ShowExtensions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_browser_page("about:extensions", window, cx);
    }

    /// When a tab already shows the page, this function activates that tab.
    pub(super) fn show_browser_page(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = self
            .tabs
            .iter()
            .find(|tab| tab.url.starts_with(url))
            .map(|tab| tab.id);
        match existing {
            Some(tab) => {
                self.activate_tab(tab, window, cx);
                self.focus_active_tab(window, cx);
            }
            None => self.open_tab(url, window, cx),
        }
    }

    pub(super) fn show_downloads(
        &mut self,
        _: &ShowDownloads,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_downloads_panel(window, cx);
    }
}
