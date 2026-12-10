//! What a browser window has to do with the others: what it opens with, moving tabs between windows, the session that
//! it is part of, and the tabs and windows that the user closed and opens again.
//!
//! The tabs of a restored session wait until they are first shown before the engine opens them, so that a long session
//! does not start a process for each of its tabs at once.
//!
//! A private window's tabs are in the engine's private session, which keeps no history, and forgets its cookies, its
//! storage and its downloads once the last private window closes. A private window is in no session, and its tabs move
//! only to other private windows.

use std::collections::HashMap;

use gpui::{App, Context, SharedString, Window};

use super::{
    Browser, NewPrivateWindow, NewWindow, OpenTab, ReopenClosedTab, Tab, page_popups::Entry,
    tabs::on_browser,
};
use crate::{
    engine::{TabId, WindowId},
    hub::{Closed, Hub},
    session::{SessionGroup, SessionTab, SessionWindow},
    tab_groups::{GroupColor, GroupId, TabGroup},
};

/// What a browser window opens with, once the engine is ready.
pub enum WindowContents {
    /// What the browser opens when it starts: the last session, or the pinned tabs, and the pages it was asked to open.
    Startup,
    NewTabPage,
    Session(SessionWindow),
    Urls(Vec<String>),
    /// A tab that moves from another window.
    Tab(Box<MovedTab>),
    /// A tab that the engine opened in no window, as no window was as private as the tab.
    OpenedTab {
        tab: TabId,
        activate: bool,
    },
}

/// Whether a window's tabs are in the private session.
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

/// A tab on its way from one window to another, with what its old window knew of it.
pub struct MovedTab(Tab);

impl Browser {
    /// Whether the tab is one of this window's, or its extension popup, whose events come as a tab's do.
    pub fn has_tab(&self, tab: TabId) -> bool {
        self.tab_index(tab).is_some() || self.extension_popup_tab() == Some(tab)
    }

    pub fn privacy(&self) -> Privacy {
        self.privacy
    }

    /// What the window shows, as its title says.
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

    /// The window's tabs and groups, for the session, unless the window has not opened what it opens with yet. A
    /// private window leaves nothing to the session.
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
        })
    }

    /// The engine runs, which it did before the window opened: the window takes the settings that it missed, and opens
    /// what it opens with.
    pub(super) fn engine_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hub = Hub::global(cx);
        let appearance_settings = hub.appearance_settings();
        let tab_settings = hub.tab_settings();
        let extension_actions = hub.extension_actions();
        if let Some(settings) = appearance_settings {
            self.appearance_settings = settings;
            self.update_theme(window, cx);
        }
        if let Some(settings) = tab_settings {
            self.tab_settings_changed(settings, cx);
        }
        if let Some((actions, has_extensions)) = extension_actions {
            self.extension_actions_changed(actions, has_extensions, window, cx);
        }
        if let Some(engine) = &self.engine {
            engine.set_system_appearance(super::window_is_dark(window));
        }
        self.open_pending_contents(window, cx);
    }

    /// Opens what the window opens with, unless it did already.
    pub(super) fn open_pending_contents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(contents) = self.pending_contents.take() else {
            return;
        };
        match contents {
            WindowContents::Startup => {
                let (first, others) = Hub::take_startup(cx);
                self.restore_session_window(first, window, cx);
                for other in others {
                    cx.defer(move |cx| {
                        Hub::open_background_window(WindowContents::Session(other), cx)
                    });
                }
            }
            WindowContents::NewTabPage => self.open_tab("", window, cx),
            WindowContents::Session(session) => self.restore_session_window(session, window, cx),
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
                self.tabs.push(Tab::new(tab));
                if activate || self.active_tab.is_none() {
                    self.activate_tab(tab, window, cx);
                    self.focus_page(window, cx);
                }
                cx.notify();
            }
        }
    }

    /// Opens the tabs and groups of a window of a session. Only the active tab loads until the others are shown.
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
            let mut tab = Tab::new(id);
            tab.title = match (saved.title.is_empty(), saved.url.is_empty()) {
                (false, _) => saved.title.into(),
                (true, false) => saved.url.clone().into(),
                (true, true) => tab.title,
            };
            tab.url = saved.url.into();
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
                if self.active_tab_is_new_tab_page() {
                    self.focus_location_bar(window, cx);
                } else {
                    self.focus_page(window, cx);
                }
            }
            None => self.open_tab("", window, cx),
        }
        cx.notify();
    }

    /// Has the engine open a tab of a restored session, which it had not yet. Returns whether it did.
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
        let url = {
            let tab = &mut self.tabs[index];
            tab.unloaded = false;
            tab.is_loading = true;
            tab.url.to_string()
        };
        let (size, scale_factor) = self
            .page_state
            .borrow()
            .last_size()
            .unwrap_or((super::DEFAULT_PAGE_SIZE, window.scale_factor()));
        engine.create_tab(tab, self.window_id, &url, size, scale_factor, active);
        true
    }

    /// Takes the tab out of this window, for another one to show.
    fn detach_tab(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<MovedTab> {
        let index = self.tab_index(tab)?;
        let source = &mut self.tabs[index];
        // What the page asked would be lost on the way.
        let had_dialog = source.dialog.take().is_some();
        let favicon = source.favicon.take();
        let mut moved = Tab::new(tab);
        moved.title = source.title.clone();
        moved.url = source.url.clone();
        moved.is_loading = source.is_loading;
        moved.can_go_back = source.can_go_back;
        moved.can_go_forward = source.can_go_forward;
        moved.cursor = source.cursor;
        moved.pinned = source.pinned;
        moved.unloaded = source.unloaded;
        moved.zoom = source.zoom;
        moved.favicon = favicon.clone();
        if had_dialog && let Some(engine) = &self.engine {
            engine.dialog_closed(tab, false, None);
        }
        // The icon is a texture of this window's, which the other window makes its own.
        if let Some(favicon) = favicon {
            cx.drop_image(favicon, Some(window));
        }
        self.remove_tab(tab, window, cx);
        Some(MovedTab(moved))
    }

    /// Shows a tab that moved from another window, as the active one.
    pub fn adopt_moved_tab(
        &mut self,
        moved: MovedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let MovedTab(tab) = moved;
        let id = tab.id;
        if !tab.unloaded
            && let Some(engine) = &self.engine
        {
            engine.move_tab_to_window(id, self.window_id);
        }
        let at = if tab.pinned {
            self.pinned_count()
        } else {
            self.tabs.len()
        };
        self.tabs.insert(at, tab);
        self.activate_tab(id, window, cx);
        self.focus_page(window, cx);
        cx.notify();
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

    /// The tab menu's entries that move the tab to a new window, or to one of the others.
    pub(super) fn move_to_window_entries(&self, tab: TabId, cx: &mut Context<Self>) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let mut entries = vec![
            Entry::item(
                "Move to New Window",
                on_browser(&browser, move |this, window, cx| {
                    this.move_tab_to_new_window(tab, window, cx)
                }),
            )
            // The window's only tab would leave it empty.
            .enabled(self.tabs.len() > 1),
        ];
        // A tab stays in the session it is in.
        let others = Hub::other_windows(self.window_id, self.privacy, cx);
        if !others.is_empty() {
            entries.push(Entry::Submenu(
                "Move to Window".into(),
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

    /// Remembers a tab that the user closes, to open it again.
    pub(super) fn remember_closed_tab(&self, tab: TabId, cx: &mut App) {
        let Some(index) = self.tab_index(tab) else {
            return;
        };
        // A private tab leaves nothing behind.
        if self.privacy.is_private() {
            return;
        }
        let saved = session_tab(&self.tabs[index]);
        // A new tab page has nothing to open again.
        if saved.url.is_empty() || super::new_tab_page::is_new_tab_page(&saved.url) {
            return;
        }
        Hub::tab_closed(self.window_id, index, saved, cx);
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

    /// Opens the tab or the window that the user closed last.
    pub(super) fn reopen_closed_tab(
        &mut self,
        _: &ReopenClosedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match Hub::pop_closed(cx) {
            Some(Closed::Tab {
                window: owner,
                index,
                tab,
            }) if owner == self.window_id
                || (!Hub::global(cx).has_window(owner) && !self.privacy.is_private()) =>
            {
                self.reopen_tab(index, tab, window, cx)
            }
            // A tab of a window that closed opens again in a window of its own rather than in a private one.
            Some(Closed::Tab {
                window: owner, tab, ..
            }) if !Hub::global(cx).has_window(owner) => {
                let url = tab.url;
                cx.defer(move |cx| Hub::open_window(WindowContents::Urls(vec![url]), cx))
            }
            Some(Closed::Tab {
                window: owner,
                index,
                tab,
            }) => cx.defer(move |cx| {
                Hub::with_browser(owner, cx, |browser, window, cx| {
                    browser.reopen_tab(index, tab, window, cx)
                })
            }),
            Some(Closed::Window(session)) => {
                cx.defer(move |cx| Hub::open_window(WindowContents::Session(session), cx))
            }
            None => {}
        }
    }

    /// Opens a closed tab again where it was, in its group if that is still there around it.
    fn reopen_tab(
        &mut self,
        index: usize,
        saved: SessionTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            after: before.map(|tab| tab.id),
            pinned: saved.pinned,
            background: false,
        };
        if let Some(tab) = self.open_tab_with(&saved.url, options, window, cx)
            && let Some(tab) = self.tab_mut(tab)
        {
            tab.group = group;
            if !saved.title.is_empty() {
                tab.title = saved.title.into();
            }
        }
        cx.notify();
    }

    /// The window closed: its tabs close with it, and it can open again.
    pub(super) fn released(&mut self, cx: &mut App) {
        let contents = self.session_window();
        if !Hub::global(cx).is_quitting()
            && let Some(engine) = &self.engine
        {
            for tab in self.tabs.iter().filter(|tab| !tab.unloaded) {
                engine.close_tab(tab.id);
            }
            engine.close_window(self.window_id);
        }
        Hub::window_closed(self.window_id, contents, cx);
    }
}

fn session_tab(tab: &Tab) -> SessionTab {
    SessionTab {
        url: tab.url.to_string(),
        title: tab.title.to_string(),
        pinned: tab.pinned,
        group: tab.group.map(|group| group.0),
    }
}
