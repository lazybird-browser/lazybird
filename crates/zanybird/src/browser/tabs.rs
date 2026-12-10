//! What the user does to a tab other than show it: its context menu, pinning, duplicating, and closing the tabs around
//! it.
//!
//! Pinned tabs come first in the list of tabs, in no group. They show only their icons, and only unpinning one lets it
//! be closed. The browser remembers them from one run to the next.

use std::rc::Rc;

use gpui::{AnyElement, ClipboardItem, Context, WeakEntity, Window, div, prelude::*, px};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use super::{
    Browser, Reload, Tab,
    page_popups::{Entry, Handler},
};
use crate::{engine::TabId, theme::Theme};

/// The color of what tells the user that a page records them, as the system's own indicators are.
const RECORDING_COLOR: u32 = 0xe5484d;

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
        let muted = self.tabs[index].muted;
        let unloaded = self.tabs[index].unloaded;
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

        let mut entries = vec![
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
            Entry::item(
                if muted { "Unmute Tab" } else { "Mute Tab" },
                on_browser(&browser, move |this, _, cx| this.toggle_tab_muted(tab, cx)),
            )
            // A tab that hasn't loaded has no page to mute yet.
            .enabled(!unloaded),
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
        // Moving the tab to another window goes after the split's entries.
        let at = entries
            .iter()
            .position(|entry| matches!(entry, Entry::Separator))
            .unwrap_or(entries.len());
        entries.splice(at..at, self.move_to_window_entries(tab, cx));
        self.show_chrome_menu(entries, window, cx);
    }

    pub(super) fn toggle_tab_muted(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(state) = self.tab_mut(tab) else {
            return;
        };
        if state.unloaded {
            return;
        }
        // The tab shows the new state at once, which the engine then confirms.
        state.muted = !state.muted;
        let muted = state.muted;
        if let Some(engine) = &self.engine {
            engine.set_muted(tab, muted);
        }
        cx.notify();
    }

    /// The icons that say what the tab's page does: that it uses the camera, the microphone or the user's location,
    /// and a button that mutes or unmutes its sound while it plays sound or is muted. A muted tab keeps its button, as
    /// that is where it is unmuted.
    pub(super) fn render_tab_indicators(
        &self,
        tab: &Tab,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let indicators = tab.indicators;
        let shows_audio = indicators.playing_audio || tab.muted;
        if !shows_audio
            && !indicators.using_camera
            && !indicators.using_microphone
            && !indicators.using_location
        {
            return None;
        }
        let recording = gpui::rgb(RECORDING_COLOR);
        let status_icon = |icon: IconName, color| {
            div()
                .flex_none()
                .text_color(color)
                .child(Icon::new(icon).size(px(13.)))
        };
        let id = tab.id;
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .when(indicators.using_camera, |this| {
                    this.child(status_icon(IconName::Video, recording.into()))
                })
                .when(indicators.using_microphone, |this| {
                    this.child(status_icon(IconName::Mic, recording.into()))
                })
                .when(indicators.using_location, |this| {
                    this.child(status_icon(IconName::Navigation, theme.accent))
                })
                .when(shows_audio, |this| {
                    this.child(
                        div()
                            .id(("tab-audio", id))
                            .debug_selector(move || format!("tab-audio-{id}"))
                            .flex_none()
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .text_color(if tab.muted {
                                theme.muted_text
                            } else {
                                theme.text
                            })
                            .hover(|this| this.bg(theme.hover).text_color(theme.text))
                            .child(
                                Icon::new(if tab.muted {
                                    IconName::VolumeX
                                } else {
                                    IconName::Volume2
                                })
                                .size(px(13.)),
                            )
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_tab_muted(id, cx);
                            })),
                    )
                })
                .into_any_element(),
        )
    }

    /// A small mark on a tab's icon, for the tabs that show only their icons, saying that the page plays sound, is
    /// muted, or records the user. Clicking the sound's mark mutes or unmutes the tab.
    pub(super) fn render_tab_icon_badge(
        &self,
        tab: &Tab,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let indicators = tab.indicators;
        let id = tab.id;
        let badge = div()
            .absolute()
            .right(px(-6.))
            .bottom(px(-6.))
            .size(px(13.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border);
        if indicators.using_camera || indicators.using_microphone {
            return Some(
                badge
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(gpui::rgb(RECORDING_COLOR)),
                    )
                    .into_any_element(),
            );
        }
        if !indicators.playing_audio && !tab.muted {
            return None;
        }
        Some(
            badge
                .id(("tab-icon-audio", id))
                .debug_selector(move || format!("tab-icon-audio-{id}"))
                .cursor_pointer()
                .text_color(theme.text)
                .child(
                    Icon::new(if tab.muted {
                        IconName::VolumeX
                    } else {
                        IconName::Volume2
                    })
                    .size(px(9.)),
                )
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_tab_muted(id, cx);
                }))
                .into_any_element(),
        )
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
        cx.notify();
    }
}
