//! Pinned tabs come first in the tab list and are in no group. They show only their icons. The user must unpin a tab
//! before closing it. The browser keeps pinned tabs from one run to the next.

pub(super) mod closing;
pub(super) mod drag;
pub(super) mod lifecycle;
pub(super) mod previews;
pub(super) mod split;
pub(super) mod strip;

use std::rc::Rc;

use gpui::{
    AnyElement, ClipboardItem, ClipboardKind, Context, SharedString, WeakEntity, Window, div,
    prelude::*, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use super::{
    Browser, Reload, Tab, TabLayout,
    page_popups::{Entry, Handler},
};
use crate::{
    engine::{ExtensionMenuOwner, TabId, TabSettings, UnloadCheck},
    floating_window,
    theme::Theme,
};

/// The same red as the system's own recording indicators.
const RECORDING_COLOR: u32 = 0xe5484d;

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

/// The process of a tab ends only when none of its tabs is loaded. So the tabs of a site unload together, as in Ladybird.
fn unload_label(check: UnloadCheck) -> String {
    match check {
        UnloadCheck::Unloads { other_tabs: 1 } => {
            "Unload This and 1 Other Tab from the Same Site".into()
        }
        UnloadCheck::Unloads { other_tabs } if other_tabs > 1 => {
            format!("Unload This and {other_tabs} Other Tabs from the Same Site")
        }
        UnloadCheck::Unloads { .. } | UnloadCheck::Kept | UnloadCheck::Unknown => {
            "Unload Tab".into()
        }
    }
}

impl Browser {
    pub(super) fn tab_is_pinned(&self, tab: TabId) -> bool {
        self.tabs
            .iter()
            .any(|candidate| candidate.id == tab && candidate.pinned)
    }

    /// Pinned tabs are always the first tabs in the list.
    pub(super) fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|tab| tab.pinned).count()
    }

    /// The menu of the empty place beside the tabs, with the items of Ladybird's.
    pub(super) fn show_tab_list_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browser = cx.entity().downgrade();
        let mut entries = vec![
            Entry::item(
                "New Tab",
                on_browser(&browser, |this, window, cx| this.open_tab("", window, cx)),
            )
            .shortcut(super::NewTab),
            Entry::item(
                "Reopen Closed Tab",
                on_browser(&browser, |this, window, cx| {
                    this.reopen_closed_tab(&super::ReopenClosedTab, window, cx)
                }),
            )
            .shortcut(super::ReopenClosedTab)
            .enabled(crate::hub::Hub::has_closed(cx)),
            Entry::Separator,
        ];
        if floating_window::CAN_STAY_ON_TOP {
            entries.extend([
                Entry::item(
                    "Always on Top",
                    on_browser(&browser, |this, window, _| {
                        this.always_on_top = !this.always_on_top;
                        floating_window::set_always_on_top(window, this.always_on_top);
                    }),
                )
                .checked(self.always_on_top),
                Entry::Separator,
            ]);
        }
        entries.push(Entry::submenu(
            "Tab Layout",
            self.tab_layout_entries(&browser),
        ));
        self.show_chrome_menu(entries, window, cx);
    }

    fn tab_layout_entries(&self, browser: &WeakEntity<Browser>) -> Vec<Entry> {
        let current = (self.tab_layout(), self.sidebar_on_right());
        [
            ("Along the Top", TabLayout::Horizontal, false),
            ("Down the Left Side", TabLayout::Vertical, false),
            ("Down the Right Side", TabLayout::Vertical, true),
            ("In the Sidebar", TabLayout::Sidebar, false),
        ]
        .into_iter()
        .map(|(label, layout, on_right)| {
            Entry::item(
                label,
                on_browser(browser, move |this, _, cx| {
                    let settings = this.tab_settings;
                    this.change_tab_settings(
                        TabSettings {
                            vertical_tabs: layout != TabLayout::Horizontal,
                            everything_in_sidebar: layout == TabLayout::Sidebar,
                            // The other layouts keep the side for when the tabs go back to one.
                            vertical_tabs_on_right: if layout == TabLayout::Vertical {
                                on_right
                            } else {
                                settings.vertical_tabs_on_right
                            },
                            ..settings
                        },
                        cx,
                    )
                }),
            )
            .checked(current == (layout, on_right))
        })
        .collect()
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
        let sharing_display = self.tabs[index].indicators.sharing_display;
        let unloaded = self.tabs[index].unloaded;
        let url = self.tabs[index].url.to_string();
        let has_others = self
            .tabs
            .iter()
            .any(|other| other.id != tab && !other.pinned);
        let has_below = self.tabs[index + 1..].iter().any(|other| !other.pinned);
        let in_group = self.tabs[index].group.is_some();
        let in_split = self.is_split(tab);
        let has_split = self.split_of(tab).is_some();
        let is_active = self.active_tab == Some(tab);
        // Ladybird keeps a pinned tab, a tab that shows and the tabs of a private window loaded. The active tab can
        // unload after another tab shows in its place.
        let unload_check = if !unloaded
            && !pinned
            && !in_split
            && !self.privacy.is_private()
            && self.tabs.len() > 1
        {
            self.engine
                .as_ref()
                .map_or(UnloadCheck::Unknown, |engine| engine.unload_check(tab))
        } else {
            UnloadCheck::Kept
        };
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
            // A tab that has not loaded has no page to mute yet.
            .enabled(!unloaded),
        ];
        if sharing_display {
            entries.push(Entry::item(
                "Stop Sharing",
                on_browser(&browser, move |this, _, _| this.stop_sharing_display(tab)),
            ));
        }
        entries.extend([
            Entry::item(
                unload_label(unload_check),
                on_browser(&browser, move |this, window, cx| {
                    this.unload_tab(tab, window, cx)
                }),
            )
            .enabled(unload_check != UnloadCheck::Kept),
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
            if has_split {
                Entry::item(
                    "Close Split View",
                    on_browser(&browser, move |this, window, cx| {
                        this.end_split_of(tab, window, cx)
                    }),
                )
                .shortcut(super::ToggleSplitView)
            } else {
                let open = Entry::item(
                    "Open in Split View",
                    on_browser(&browser, move |this, window, cx| {
                        // The tab that shows pairs with another tab, as with the key binding.
                        if is_active {
                            this.toggle_split_view(&super::ToggleSplitView, window, cx)
                        } else {
                            this.open_split(tab, window, cx)
                        }
                    }),
                );
                if is_active {
                    open.shortcut(super::ToggleSplitView)
                } else {
                    open
                }
            },
            Entry::Separator,
            Entry::item(
                "Copy Link",
                on_browser(&browser, {
                    let url = url.clone();
                    move |_, _, cx| {
                        cx.write_clipboard(
                            ClipboardKind::Standard,
                            ClipboardItem::new_string(url.clone()),
                        )
                    }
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
        ]);
        // The entries that move the tab to another window go after the split's entries.
        let at = entries
            .iter()
            .position(|entry| matches!(entry, Entry::Separator))
            .unwrap_or(entries.len());
        entries.splice(at..at, self.move_to_window_entries(tab, cx));
        let contents = self.with_extension_items(entries, Some(tab), ExtensionMenuOwner::Tab);
        self.show_chrome_menu(contents, window, cx);
    }

    pub(super) fn unload_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab == Some(tab) {
            // Ladybird unloads only a hidden tab. So the tab that showed before takes its place, or else the tab below.
            let Some(index) = self.tab_index(tab) else {
                return;
            };
            let previous = self
                .previous_active_tabs
                .iter()
                .rev()
                .copied()
                .find(|other| *other != tab && self.tab_index(*other).is_some());
            let neighbor = self
                .tabs
                .get(index + 1)
                .or_else(|| index.checked_sub(1).and_then(|above| self.tabs.get(above)))
                .map(|other| other.id);
            let Some(next) = previous.or(neighbor) else {
                return;
            };
            self.activate_tab(next, window, cx);
            self.focus_active_tab(window, cx);
        }
        if let Some(engine) = &self.engine {
            engine.unload_tab(tab);
        }
    }

    pub(super) fn toggle_tab_muted(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(state) = self.tab_mut(tab) else {
            return;
        };
        if state.unloaded {
            return;
        }
        // The tab shows the new state at once. The engine confirms it later.
        state.muted = !state.muted;
        let muted = state.muted;
        if let Some(engine) = &self.engine {
            engine.set_muted(tab, muted);
        }
        cx.notify();
    }

    fn stop_sharing_display(&mut self, tab: TabId) {
        if let Some(engine) = &self.engine {
            engine.stop_sharing_display(tab);
        }
    }

    /// A muted tab keeps its sound button, because the user unmutes the tab with it.
    pub(super) fn render_tab_indicators(
        &self,
        tab: &Tab,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let indicators = tab.indicators;
        let shows_audio = indicators.playing_audio || tab.muted;
        if !shows_audio
            && !indicators.sharing_display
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
                .when(indicators.sharing_display, |this| {
                    let tooltip: SharedString = stop_sharing_tooltip(&tab.shared_displays).into();
                    this.child(
                        div()
                            .id(("tab-stop-sharing", id))
                            .debug_selector(move || format!("tab-stop-sharing-{id}"))
                            .flex_none()
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .text_color(recording)
                            .hover(|this| this.bg(theme.hover))
                            .child(Icon::new(IconName::ScreenShare).size(px(13.)))
                            .tooltip(move |window, cx| {
                                gpui_component::tooltip::Tooltip::new(tooltip.clone())
                                    .build(window, cx)
                            })
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.stop_sharing_display(id);
                            })),
                    )
                })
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
        if indicators.using_camera || indicators.using_microphone || indicators.sharing_display {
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
        self.close_tabs(tabs, window, cx);
    }

    pub(super) fn duplicate_tab(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(original) = self.tabs.iter().find(|candidate| candidate.id == tab) {
            let url = original.url.to_string();
            let copy = super::OpenTab {
                copied_tab: Some(tab),
                ..Default::default()
            };
            self.open_tab_beside_with(tab, &url, copy, window, cx);
        }
    }

    /// The new tab goes after `tab`, in the same group.
    pub(super) fn open_tab_beside(
        &mut self,
        tab: TabId,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab_beside_with(tab, url, super::OpenTab::default(), window, cx);
    }

    fn open_tab_beside_with(
        &mut self,
        tab: TabId,
        url: &str,
        options: super::OpenTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self
            .tabs
            .iter()
            .find(|candidate| candidate.id == tab)
            .map(|tab| tab.group)
        else {
            return;
        };
        let Some(copy) = self.open_tab_with(
            url,
            super::OpenTab {
                placement: super::TabPlacement::After(tab),
                ..options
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

    /// The tab moves to just after the other tabs of its group. So the tabs of the group stay next to each other.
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
        if !moved.unloaded
            && let Some(engine) = &self.engine
        {
            engine.set_tab_pinned(tab, pinned);
        }
        let to = self.pinned_count();
        self.tabs.insert(to, moved);
        self.prune_groups();
        cx.notify();
    }
}

fn stop_sharing_tooltip(displays: &[crate::engine::SharedDisplay]) -> String {
    use crate::engine::SharedDisplayKind;
    match displays {
        [display] if !display.label.is_empty() => format!("Stop Sharing “{}”", display.label),
        [display] => match display.kind {
            SharedDisplayKind::Screen => "Stop Sharing Your Screen".to_owned(),
            SharedDisplayKind::Window => "Stop Sharing a Window".to_owned(),
        },
        _ => "Stop Sharing".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::stop_sharing_tooltip;
    use crate::engine::{SharedDisplay, SharedDisplayKind};

    #[test]
    fn the_stop_button_names_what_the_tab_shares() {
        let display = |kind, label: &str| SharedDisplay {
            kind,
            label: label.to_owned(),
        };
        assert_eq!(
            stop_sharing_tooltip(&[display(SharedDisplayKind::Window, "Notes")]),
            "Stop Sharing “Notes”"
        );
        assert_eq!(
            stop_sharing_tooltip(&[display(SharedDisplayKind::Screen, "")]),
            "Stop Sharing Your Screen"
        );
        assert_eq!(
            stop_sharing_tooltip(&[
                display(SharedDisplayKind::Screen, "Built-in Display"),
                display(SharedDisplayKind::Window, "Notes"),
            ]),
            "Stop Sharing"
        );
    }
}
