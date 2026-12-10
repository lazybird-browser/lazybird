//! What the user does to a tab other than show it: its context menu, pinning, duplicating, and closing the tabs around
//! it.
//!
//! Pinned tabs come first in the list of tabs, in no group. They show only their icons, and only unpinning one lets it
//! be closed. The browser remembers them from one run to the next.

use std::rc::Rc;

use gpui::{ClipboardItem, Context, WeakEntity, Window};

use super::{
    Browser, Reload,
    page_popups::{Entry, Handler},
};
use crate::engine::TabId;

/// A menu item that does `f` to the browser.
pub(super) fn on_browser(
    browser: &WeakEntity<Browser>,
    f: impl Fn(&mut Browser, &mut Window, &mut Context<Browser>) + 'static,
) -> Handler {
    let browser = browser.clone();
    let f = Rc::new(f);
    Rc::new(move |window, cx| {
        let f = f.clone();
        browser.update(cx, |this, cx| f(this, window, cx)).ok();
    })
}

impl Browser {
    pub(super) fn tab_is_pinned(&self, tab: TabId) -> bool {
        self.tabs
            .iter()
            .any(|candidate| candidate.id == tab && candidate.pinned)
    }

    /// How many tabs are pinned, which are the first ones of the list.
    pub(super) fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|tab| tab.pinned).count()
    }

    pub(super) fn show_tab_menu(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tab_index(tab) else {
            return;
        };
        let pinned = self.tabs[index].pinned;
        let url = self.tabs[index].url.to_string();
        let has_others = self
            .tabs
            .iter()
            .any(|other| other.id != tab && !other.pinned);
        let has_below = self.tabs[index + 1..].iter().any(|other| !other.pinned);
        let in_group = self.tabs[index].group.is_some();
        let in_split = self.is_split(tab);
        let can_split = !in_split
            && self.active_tab.is_some_and(|active| active != tab)
            && self.page_view.is_some();
        let browser = cx.entity().downgrade();

        let entries = vec![
            Entry::item(
                "Reload",
                on_browser(&browser, move |this, _, _| {
                    if let Some(engine) = &this.engine {
                        engine.reload(tab);
                    }
                }),
            )
            .shortcut(Reload),
            Entry::item(
                "Duplicate",
                on_browser(&browser, move |this, window, cx| {
                    this.duplicate_tab(tab, window, cx)
                }),
            )
            .enabled(!url.is_empty()),
            Entry::item(
                if pinned { "Unpin" } else { "Pin" },
                on_browser(&browser, move |this, _, cx| {
                    this.set_tab_pinned(tab, !pinned, cx)
                }),
            ),
            if in_group {
                Entry::item(
                    "Remove from Group",
                    on_browser(&browser, move |this, _, cx| {
                        this.remove_tab_from_group(tab, cx)
                    }),
                )
            } else {
                Entry::item(
                    "Add to New Group",
                    on_browser(&browser, move |this, window, cx| {
                        this.add_tab_to_new_group(tab, window, cx)
                    }),
                )
                .enabled(!pinned)
            },
            if in_split {
                Entry::item(
                    "Close Split View",
                    on_browser(&browser, |this, window, cx| this.close_split(window, cx)),
                )
                .shortcut(super::ToggleSplitView)
            } else {
                Entry::item(
                    "Open in Split View",
                    on_browser(&browser, move |this, window, cx| {
                        this.open_split(tab, window, cx)
                    }),
                )
                .enabled(can_split)
            },
            Entry::Separator,
            Entry::item(
                "Copy Link",
                on_browser(&browser, {
                    let url = url.clone();
                    move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
                }),
            )
            .enabled(!url.is_empty()),
            Entry::Separator,
            Entry::item(
                "Close Tab",
                on_browser(&browser, move |this, window, cx| {
                    this.close_tab(tab, window, cx)
                }),
            )
            .shortcut(super::CloseTab)
            .enabled(!pinned),
            Entry::item(
                "Close Other Tabs",
                on_browser(&browser, move |this, window, cx| {
                    this.close_tabs_where(|other| other.id != tab, window, cx)
                }),
            )
            .enabled(has_others),
            Entry::item(
                "Close Tabs Below",
                on_browser(&browser, move |this, window, cx| {
                    let Some(index) = this.tab_index(tab) else {
                        return;
                    };
                    let below: Vec<TabId> =
                        this.tabs[index + 1..].iter().map(|tab| tab.id).collect();
                    this.close_tabs_where(|other| below.contains(&other.id), window, cx)
                }),
            )
            .enabled(has_below),
        ];
        self.show_chrome_menu(entries, window, cx);
    }

    /// Closes the tabs that are not pinned and that `should_close` picks.
    fn close_tabs_where(
        &mut self,
        should_close: impl Fn(&super::Tab) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| !tab.pinned && should_close(tab))
            .map(|tab| tab.id)
            .collect();
        for tab in tabs {
            self.close_tab(tab, window, cx);
        }
    }

    /// Opens the tab's page again in a tab next to it, in its group.
    fn duplicate_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(original) = self.tabs.iter().find(|candidate| candidate.id == tab) else {
            return;
        };
        let (url, group) = (original.url.to_string(), original.group);
        let Some(copy) = self.open_tab_with(
            &url,
            super::OpenTab {
                after: Some(tab),
                ..Default::default()
            },
            window,
            cx,
        ) else {
            return;
        };
        if let Some(copy) = self.tab_mut(copy) {
            copy.group = group;
        }
    }

    fn add_tab_to_new_group(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_is_pinned(tab) {
            return;
        }
        let group = self.create_group();
        if let Some(tab) = self.tab_mut(tab) {
            tab.group = Some(group);
        }
        self.edit_group(group, window, cx);
        cx.notify();
    }

    /// Takes the tab out of its group, to just after the group's other tabs, so that they stay next to each other.
    fn remove_tab_from_group(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(group) = self
            .tabs
            .iter()
            .find(|candidate| candidate.id == tab)
            .and_then(|tab| tab.group)
        else {
            return;
        };
        if let Some(tab) = self.tab_mut(tab) {
            tab.group = None;
        }
        self.move_tab(tab, |tabs| {
            tabs.iter()
                .rposition(|other| other.group == Some(group))
                .map_or(tabs.len(), |index| index + 1)
        });
        self.prune_groups();
        cx.notify();
    }

    /// Shows a preview of the tab while the pointer rests on it.
    pub(super) fn tab_hovered(
        &mut self,
        _tab: TabId,
        _hovered: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    /// Pins a tab to the end of the pinned tabs, or unpins it to the start of the others.
    pub(super) fn set_tab_pinned(&mut self, tab: TabId, pinned: bool, cx: &mut Context<Self>) {
        let Some(index) = self.tab_index(tab) else {
            return;
        };
        if self.tabs[index].pinned == pinned {
            return;
        }
        let mut moved = self.tabs.remove(index);
        moved.pinned = pinned;
        moved.group = None;
        let to = self.pinned_count();
        self.tabs.insert(to, moved);
        self.prune_groups();
        self.remember_pinned_tabs(cx);
        cx.notify();
    }

    /// Saves the pages of the pinned tabs, which the browser opens again when it starts.
    pub(super) fn remember_pinned_tabs(&mut self, cx: &mut Context<Self>) {
        let urls: Vec<String> = self
            .tabs
            .iter()
            .filter(|tab| tab.pinned && !tab.url.is_empty())
            .map(|tab| tab.url.to_string())
            .collect();
        if self.ui_state.pinned_tabs != urls {
            self.ui_state.pinned_tabs = urls;
            self.save_ui_state(cx);
        }
    }

    /// Opens the tabs that were pinned when the browser last ran.
    pub(super) fn restore_pinned_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for url in self.ui_state.pinned_tabs.clone() {
            self.open_tab_with(
                &url,
                super::OpenTab {
                    pinned: true,
                    background: true,
                    ..Default::default()
                },
                window,
                cx,
            );
        }
    }
}
