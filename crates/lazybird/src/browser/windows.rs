//! The engine does not open a tab of a restored session until the tab shows for the first time. So a long session does
//! not start a process for each of its tabs at once.
//!
//! The tabs of a private window are in the engine's private session. The private session keeps no history. It forgets
//! its cookies, its storage, and its downloads when the last private window closes. A private window is in no session.
//! Its tabs move only to other private windows.

use std::collections::HashMap;

use gpui::{App, Context, SharedString, Window};

use super::{
    Browser, NewPrivateWindow, NewWindow, OpenTab, ReopenClosedTab, Tab, TabPlacement,
    page_popups::Entry, tabs::on_browser,
};
use crate::{
    engine::{
        ClosedTabHistory, LocationBarDestination, TabId, WindowId, WindowReport, WindowState,
    },
    hub::{Closed, Hub},
    session::{SessionGroup, SessionTab, SessionWindow},
    tab_groups::{GroupColor, GroupId, TabGroup},
};

/// The window opens its contents only after the engine is ready.
pub enum WindowContents {
    /// The last session or the pinned tabs, and also the pages that the browser must open when it starts.
    Startup,
    NewTabPage,
    Session(SessionWindow),
    Urls(Vec<String>),
    Tab(Box<MovedTab>),
    /// The engine opened the tab in no window, because no window had the same privacy as the tab.
    OpenedTab {
        tab: TabId,
        activate: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Privacy {
    #[default]
    Normal,
    Private,
}

impl Privacy {
    pub fn of(is_private: bool) -> Self {
        if is_private {
            Self::Private
        } else {
            Self::Normal
        }
    }

    pub fn is_private(self) -> bool {
        self == Self::Private
    }
}

pub struct MovedTab(Tab);

impl MovedTab {
    pub(super) fn id(&self) -> TabId {
        self.0.id
    }
}

impl Browser {
    /// The extension popup and the extension sidebars of the window also count, because their events come as the
    /// events of a tab.
    pub fn has_tab(&self, tab: TabId) -> bool {
        self.tab_index(tab).is_some()
            || self.extension_popup_tab() == Some(tab)
            || self.has_extension_sidebar(tab)
    }

    pub fn privacy(&self) -> Privacy {
        self.privacy
    }

    /// The window waits for the engine before it opens what it was opened with.
    pub fn is_starting(&self) -> bool {
        self.pending_contents.is_some()
    }

    pub fn window_title(&self) -> SharedString {
        let title = self
            .active_tab()
            .map(|tab| tab.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "New Window".into());
        let title: SharedString = match self.tabs.len() {
            0 | 1 => title,
            count => format!("{title} and {} more", count - 1).into(),
        };
        match self.privacy {
            Privacy::Normal => title,
            Privacy::Private => format!("{title} (Private)").into(),
        }
    }

    /// `None` until the window opens its contents. Always `None` for a private window, because it leaves nothing to the
    /// session.
    pub fn session_window(&self) -> Option<SessionWindow> {
        if self.pending_contents.is_some() || self.privacy.is_private() {
            return None;
        }
        Some(SessionWindow {
            tabs: self.tabs.iter().map(session_tab).collect(),
            groups: self
                .groups
                .iter()
                .map(|group| SessionGroup {
                    id: group.id.0,
                    name: group.name.to_string(),
                    color: group.color.name().into(),
                    collapsed: group.collapsed,
                })
                .collect(),
            active: self.active_tab.and_then(|tab| self.tab_index(tab)),
            engine_window: Some(self.window_id),
        })
    }

    /// The engine started before this window opened. So the window missed the settings events, and it gets the settings
    /// from the hub here.
    pub(super) fn engine_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hub = Hub::global(cx);
        let appearance_settings = hub.appearance_settings();
        let tab_settings = hub.tab_settings();
        let extension_actions = hub.extension_actions();
        let welcome_settings = hub.welcome_settings();
        if let Some(settings) = appearance_settings {
            self.appearance_settings = settings;
            self.update_theme(window, cx);
        }
        if let Some(settings) = tab_settings {
            self.tab_settings_changed(settings, cx);
        }
        if let Some(settings) = welcome_settings {
            self.welcome_settings_changed(settings, window, cx);
        }
        if let Some((actions, has_extensions)) = extension_actions {
            self.extension_actions_changed(actions, has_extensions, window, cx);
        }
        if let Some(engine) = &self.engine {
            engine.set_system_appearance(super::window_is_dark(window));
        }
        self.open_pending_contents(window, cx);
    }

    /// This does nothing after the first call.
    pub(super) fn open_pending_contents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(contents) = self.pending_contents.take() else {
            return;
        };
        match contents {
            WindowContents::Startup => {
                let (first, others) = Hub::take_startup(cx);
                // The profile keeps the histories of the tabs that open again, and only those.
                if let Some(engine) = &self.engine {
                    let keys = std::iter::once(&first)
                        .chain(&others)
                        .flat_map(SessionWindow::history_keys)
                        .collect();
                    engine.keep_tab_histories(keys);
                }
                self.restore_session_window(first, window, cx);
                for other in others {
                    cx.defer(move |cx| {
                        Hub::open_background_window(WindowContents::Session(other), cx)
                    });
                }
            }
            WindowContents::NewTabPage => self.open_tab("", window, cx),
            WindowContents::Session(session) => {
                self.reopened_window = session.engine_window;
                self.restore_session_window(session, window, cx)
            }
            WindowContents::Urls(urls) => {
                for (index, url) in urls.iter().enumerate() {
                    self.open_tab_with(
                        url,
                        OpenTab {
                            background: index > 0,
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                }
                if self.tabs.is_empty() {
                    self.open_tab("", window, cx);
                }
            }
            WindowContents::Tab(moved) => self.adopt_moved_tab(*moved, window, cx),
            WindowContents::OpenedTab { tab, activate } => {
                if let Some(engine) = &self.engine {
                    engine.move_tab_to_window(tab, self.window_id);
                }
                let mut new_tab = Tab::new(tab);
                new_tab.history_key = self.give_history_key(tab, None);
                self.tabs.push(new_tab);
                if activate || self.active_tab.is_none() {
                    self.activate_tab(tab, window, cx);
                    self.focus_active_tab(window, cx);
                }
                cx.notify();
            }
        }
        if self.scripts_may_close_first_tabs
            && let Some(engine) = &self.engine
        {
            for tab in &self.tabs {
                engine.allow_scripts_to_close(tab.id);
            }
        }
    }

    fn restore_session_window(
        &mut self,
        session: SessionWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let mut groups = HashMap::new();
        for group in session.groups {
            let id = GroupId(self.next_group_id);
            self.next_group_id += 1;
            groups.insert(group.id, id);
            self.groups.push(TabGroup {
                id,
                name: group.name.into(),
                color: GroupColor::from_name(&group.color),
                collapsed: group.collapsed,
            });
        }
        let active = session.active.unwrap_or(0);
        let mut active_tab = None;
        for (index, saved) in session.tabs.into_iter().enumerate() {
            let id = engine.allocate_tab_id();
            if let Some(closed_tab) = saved.engine_tab {
                engine.restore_closed_tab_history(closed_tab, id);
            }
            let mut tab = Tab::new(id);
            tab.history_key = self.give_history_key(id, saved.history_key);
            tab.title = match (saved.title.is_empty(), saved.url.is_empty()) {
                (false, _) => saved.title.into(),
                (true, false) => saved.url.clone().into(),
                (true, true) => tab.title,
            };
            tab.url = if saved.url.is_empty() {
                super::new_tab_page::NEW_TAB_PAGE_URL.into()
            } else {
                saved.url.into()
            };
            tab.pinned = saved.pinned;
            tab.group = saved.group.and_then(|group| groups.get(&group).copied());
            tab.is_loading = false;
            tab.unloaded = true;
            // The pinned tabs stay first.
            let at = if tab.pinned {
                self.pinned_count()
            } else {
                self.tabs.len()
            };
            self.tabs.insert(at, tab);
            if index == active || active_tab.is_none() {
                active_tab = Some(id);
            }
        }
        self.prune_groups();
        match active_tab {
            Some(tab) => {
                self.activate_tab(tab, window, cx);
                self.focus_active_tab(window, cx);
            }
            None => self.open_tab("", window, cx),
        }
        cx.notify();
    }

    /// The engine opens the tab only when the tab has not loaded yet. Returns whether this asked the engine to open it.
    pub(super) fn load_tab(&mut self, tab: TabId, active: bool, window: &Window) -> bool {
        let Some(engine) = self.engine.clone() else {
            return false;
        };
        let Some(index) = self
            .tab_index(tab)
            .filter(|index| self.tabs[*index].unloaded)
        else {
            return false;
        };
        let (url, pinned) = {
            let tab = &mut self.tabs[index];
            tab.unloaded = false;
            tab.is_loading = true;
            (tab.url.to_string(), tab.pinned)
        };
        let (size, scale_factor) = self
            .page_state
            .borrow()
            .last_size()
            .unwrap_or((super::DEFAULT_PAGE_SIZE, window.scale_factor()));
        engine.create_tab(
            tab,
            self.window_id,
            &url,
            LocationBarDestination::Url,
            size,
            scale_factor,
            active,
        );
        if pinned {
            engine.set_tab_pinned(tab, true);
        }
        // Extensions see a tab only while it has a page. The window's tabs stay the same, so the window must report again.
        self.window_report = None;
        true
    }

    pub(super) fn tab_discarded(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_active = self.active_tab == Some(tab);
        let Some(state) = self.tab_mut(tab) else {
            return;
        };
        state.unloaded = true;
        state.is_loading = false;
        // The page that comes back has a tree of its own, which the browser asks for again.
        state.accessibility = None;
        // The engine tells the history of the tab again when the tab comes back.
        state.can_go_back = false;
        state.can_go_forward = false;
        state.dialog = None;
        state.permission_prompts.clear();
        state.passkey = None;
        state.indicators = Default::default();
        let frame = state.frame.take();
        if let Some((image, _)) = frame {
            cx.drop_image(image, Some(window));
        }
        self.file_pickers.remove(&tab);
        // The user came back to the tab while the engine discarded it.
        if is_active {
            self.load_tab(tab, true, window);
        }
        cx.notify();
    }

    pub(super) fn detach_tab(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<MovedTab> {
        let index = self.tab_index(tab)?;
        let source = &mut self.tabs[index];
        // A page dialog or a file picker does not move with the tab. So this window cancels it, and the engine gets an
        // answer.
        let had_dialog = source.dialog.take().is_some();
        let favicon = source.favicon.take();
        let mut moved = Tab::new(tab);
        moved.title = source.title.clone();
        moved.url = source.url.clone();
        moved.address = source.address.clone();
        moved.is_loading = source.is_loading;
        moved.can_go_back = source.can_go_back;
        moved.can_go_forward = source.can_go_forward;
        moved.cursor = source.cursor.clone();
        moved.pinned = source.pinned;
        moved.unloaded = source.unloaded;
        moved.crash = source.crash;
        moved.zoom = source.zoom;
        moved.history_key = source.history_key;
        moved.favicon = favicon.clone();
        if had_dialog && let Some(engine) = &self.engine {
            engine.dialog_closed(tab, false, None);
        }
        if self.file_pickers.remove(&tab).is_some()
            && let Some(engine) = &self.engine
        {
            engine.file_picker_closed(tab, &[]);
        }
        // The icon is a texture of this window. The other window makes its own texture, so this window drops its own.
        if let Some(favicon) = favicon {
            cx.drop_image(favicon, Some(window));
        }
        self.remove_tab(tab, window, cx);
        Some(MovedTab(moved))
    }

    pub fn adopt_moved_tab(
        &mut self,
        moved: MovedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = moved.0.id;
        self.insert_moved_tab(moved, None);
        self.activate_tab(id, window, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
    }

    /// Puts the tab where it ends up at `index`, or else after the other tabs. A pinned tab stays among the pinned tabs,
    /// and another tab after them.
    pub(super) fn insert_moved_tab(&mut self, moved: MovedTab, index: Option<usize>) {
        let MovedTab(tab) = moved;
        let id = tab.id;
        if !tab.unloaded
            && let Some(engine) = &self.engine
        {
            engine.move_tab_to_window(id, self.window_id);
        }
        let pinned_count = self.pinned_count();
        let at = match (tab.pinned, index) {
            (true, None) => pinned_count,
            (false, None) => self.tabs.len(),
            (true, Some(index)) => index.min(pinned_count),
            (false, Some(index)) => index.clamp(pinned_count, self.tabs.len()),
        };
        self.tabs.insert(at, tab);
        self.moved_tab = Some(id);
    }

    fn move_tab_to_new_window(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let privacy = self.privacy;
        if let Some(moved) = self.detach_tab(tab, window, cx) {
            cx.defer(move |cx| {
                Hub::open_window_with_privacy(WindowContents::Tab(Box::new(moved)), privacy, cx)
            });
        }
    }

    fn move_tab_to_window(
        &mut self,
        tab: TabId,
        target: WindowId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(moved) = self.detach_tab(tab, window, cx) {
            cx.defer(move |cx| {
                Hub::with_browser(target, cx, |browser, window, cx| {
                    browser.adopt_moved_tab(moved, window, cx)
                })
            });
        }
    }

    pub(super) fn move_to_window_entries(&self, tab: TabId, cx: &mut Context<Self>) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let mut entries = vec![
            Entry::item(
                "Move to New Window",
                on_browser(&browser, move |this, window, cx| {
                    this.move_tab_to_new_window(tab, window, cx)
                }),
            )
            // Moving the only tab would leave this window empty.
            .enabled(self.tabs.len() > 1),
        ];
        // A tab cannot leave its session. So the menu lists only the windows with the same privacy.
        let others = Hub::other_windows(self.window_id, self.privacy, cx);
        if !others.is_empty() {
            entries.push(Entry::submenu(
                "Move to Window",
                others
                    .into_iter()
                    .map(|(target, title)| {
                        Entry::item(
                            title,
                            on_browser(&browser, move |this, window, cx| {
                                this.move_tab_to_window(tab, target, window, cx)
                            }),
                        )
                    })
                    .collect(),
            ));
        }
        entries
    }

    /// Returns what the engine does with the tab's history: it keeps the history of a tab that the user can reopen.
    pub(super) fn remember_closed_tab(&self, tab: TabId, cx: &mut App) -> ClosedTabHistory {
        let Some(index) = self.tab_index(tab) else {
            return ClosedTabHistory::Forget;
        };
        // A private tab leaves nothing behind.
        if self.privacy.is_private() {
            return ClosedTabHistory::Forget;
        }
        let saved = session_tab(&self.tabs[index]);
        // A new tab page has nothing to open again.
        if saved.url.is_empty() || super::new_tab_page::is_new_tab_page(&saved.url) {
            return ClosedTabHistory::Forget;
        }
        Hub::tab_closed(self.window_id, index, saved, cx);
        ClosedTabHistory::Keep
    }

    /// Opens the URLs that another application asked for, as tabs after the others, and shows the first.
    pub fn open_urls(&mut self, urls: &[String], window: &mut Window, cx: &mut Context<Self>) {
        for (index, url) in urls.iter().enumerate() {
            self.open_tab_with(
                url,
                OpenTab {
                    background: index > 0,
                    ..Default::default()
                },
                window,
                cx,
            );
        }
    }

    pub(super) fn new_window(&mut self, _: &NewWindow, _: &mut Window, cx: &mut Context<Self>) {
        cx.defer(|cx| Hub::open_window(WindowContents::NewTabPage, cx));
    }

    pub(super) fn new_private_window(
        &mut self,
        _: &NewPrivateWindow,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.defer(|cx| {
            Hub::open_window_with_privacy(WindowContents::NewTabPage, Privacy::Private, cx)
        });
    }

    /// The last item that the user closed can also be a window.
    pub(super) fn reopen_closed_tab(
        &mut self,
        _: &ReopenClosedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match Hub::take_closed(None, cx) {
            Some(Closed::Tab {
                window: owner,
                index,
                tab,
            }) if owner == self.window_id
                || (!Hub::global(cx).has_window(owner) && !self.privacy.is_private()) =>
            {
                self.reopen_tab(index, tab, window, cx);
            }
            // The tab's window closed, and this window is private. So the tab opens in a new normal window.
            Some(Closed::Tab {
                window: owner, tab, ..
            }) if !Hub::global(cx).has_window(owner) => {
                let session = SessionWindow {
                    tabs: vec![SessionTab { group: None, ..tab }],
                    groups: Vec::new(),
                    active: Some(0),
                    engine_window: None,
                };
                cx.defer(move |cx| Hub::open_window(WindowContents::Session(session), cx))
            }
            Some(Closed::Tab {
                window: owner,
                index,
                tab,
            }) => cx.defer(move |cx| {
                Hub::with_browser(owner, cx, |browser, window, cx| {
                    browser.reopen_tab(index, tab, window, cx);
                })
            }),
            Some(Closed::Window { contents, .. }) => {
                cx.defer(move |cx| Hub::open_window(WindowContents::Session(contents), cx))
            }
            None => {}
        }
    }

    /// The tab goes back into its group only when a tab next to it is still in that group.
    pub(super) fn reopen_tab(
        &mut self,
        index: usize,
        saved: SessionTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let index = index.min(self.tabs.len());
        let before = index.checked_sub(1).and_then(|index| self.tabs.get(index));
        let after = self.tabs.get(index);
        let group = saved.group.map(GroupId).filter(|group| {
            [before, after]
                .into_iter()
                .flatten()
                .any(|neighbor| neighbor.group == Some(*group))
        });
        let options = OpenTab {
            destination_kind: LocationBarDestination::Url,
            placement: before.map_or(TabPlacement::Start, |tab| TabPlacement::After(tab.id)),
            pinned: saved.pinned,
            background: false,
            closed_tab: saved.engine_tab,
            copied_tab: None,
            history_key: saved.history_key,
            // The tab goes back to its own place, not to the end of its group.
            group: None,
        };
        let reopened = self.open_tab_with(&saved.url, options, window, cx)?;
        if let Some(tab) = self.tab_mut(reopened) {
            tab.group = group;
            if !saved.title.is_empty() {
                tab.title = saved.title.into();
            }
        }
        cx.notify();
        Some(reopened)
    }

    /// Sends extensions what they see of the window when it changed. Extensions see a window only once it opened what
    /// it opens.
    pub(super) fn report_window(&mut self, window: &Window, _: &mut App) {
        let Some(engine) = &self.engine else {
            return;
        };
        if self.pending_contents.is_some()
            || !matches!(self.engine_state, super::EngineState::Running)
        {
            return;
        }
        let bounds = window.bounds();
        let report = WindowReport {
            focused: window.is_window_active(),
            closing: false,
            state: if window.is_fullscreen() {
                WindowState::Fullscreen
            } else if window.is_maximized() {
                WindowState::Maximized
            } else {
                WindowState::Normal
            },
            bounds: (
                bounds.origin.x.as_f32().round() as i32,
                bounds.origin.y.as_f32().round() as i32,
                bounds.size.width.as_f32().round() as i32,
                bounds.size.height.as_f32().round() as i32,
            ),
            tabs: self.tabs.iter().map(|tab| tab.id).collect(),
            current_tab: self.active_tab.and_then(|tab| self.tab_index(tab)),
            moved_tab: self.moved_tab.take(),
            title_preface: self.title_preface.clone(),
        };
        // Only the report that a move makes names the moved tab. So the last report is kept without it.
        let kept = WindowReport {
            moved_tab: None,
            ..report.clone()
        };
        if self.window_report.as_ref() == Some(&kept) {
            return;
        }
        engine.report_window(self.window_id, report);
        self.window_report = Some(kept);
        if let Some(closed_window) = self.reopened_window.take() {
            engine.restore_closed_window(closed_window, self.window_id);
        }
        // An extension waits for the window that it opened until extensions can see the window.
        if let Some(request) = self.open_request.take() {
            request.send(engine, Ok(self.window_id));
        }
    }

    /// Gives the tab the key of its kept history: `key`, or a new key. A tab of a private window keeps nothing, so it has
    /// no key.
    pub(super) fn give_history_key(&self, tab: TabId, key: Option<u64>) -> Option<u64> {
        if self.privacy.is_private() {
            return None;
        }
        let key = key.unwrap_or_else(crate::session::new_history_key);
        if let Some(engine) = &self.engine {
            engine.set_tab_history_key(tab, key);
        }
        Some(key)
    }

    pub(super) fn released(&mut self, cx: &mut App) {
        let contents = self.session_window();
        let maximized = self
            .window_report
            .as_ref()
            .is_some_and(|report| report.state == WindowState::Maximized);
        if !Hub::global(cx).is_quitting()
            && let Some(engine) = &self.engine
        {
            // Extensions hear that the window closes before its tabs close.
            if let Some(report) = self.window_report.take() {
                engine.report_window(
                    self.window_id,
                    WindowReport {
                        closing: true,
                        moved_tab: None,
                        ..report
                    },
                );
            }
            // The hub tells the engine to forget the history again when it does not keep the window to reopen.
            let history = if self.privacy.is_private() {
                ClosedTabHistory::Forget
            } else {
                ClosedTabHistory::Keep
            };
            for tab in &self.tabs {
                engine.close_tab(tab.id, history);
            }
            engine.close_window(self.window_id);
        }
        if let Some(engine) = &self.engine {
            if let Some(closed_window) = self.reopened_window.take() {
                engine.forget_closed_window(closed_window);
            }
            if let Some(request) = self.open_request.take() {
                request.send(engine, Err("The window closed as it opened".into()));
            }
            for request in self.close_requests.drain(..) {
                engine.window_request_done(request, Ok(None));
            }
        }
        Hub::window_closed(self.window_id, contents, maximized, cx);
    }
}

fn session_tab(tab: &Tab) -> SessionTab {
    SessionTab {
        url: tab.url.to_string(),
        title: tab.title.to_string(),
        pinned: tab.pinned,
        group: tab.group.map(|group| group.0),
        history_key: tab.history_key,
        engine_tab: Some(tab.id),
    }
}
