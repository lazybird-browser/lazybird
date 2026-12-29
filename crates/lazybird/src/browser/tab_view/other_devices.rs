//! The tabs that are open on the user's other machines, as the last sync found them.

use std::{collections::HashMap, sync::Arc};

use gpui::{
    AnyElement, App, Context, Focusable as _, Image, ImageFormat, KeyDownEvent, MouseButton,
    SharedString, Window, div, img, prelude::*, px,
};
use gpui_component::{
    Icon,
    button::{Button, ButtonVariants as _},
};
use gpui_kit_assets::IconName;

use super::{
    Mode, NO_MATCH, ROW_HEIGHT, TabView, group_mark, matches_query, pin_mark, row_site, row_title,
    search_words,
};
use crate::{
    browser::{
        Browser, OpenTab, ShowSync,
        page_popups::chosen_for_new_tab,
        sidebar::{TabIconLook, tab_icon},
        site_of,
        sync_dialog::needs_code,
    },
    engine::HistoryPage,
    favicon::{SMALL_FAVICON, shrink_favicon_png},
    sync::{
        SyncClient,
        machines::{Machine, SyncedTab},
    },
    tab_groups::GroupColor,
    theme::Theme,
};

/// The ID of a machine, and the index of one of its tabs.
pub(super) type SyncedTabId = (String, usize);

/// The favicons that this machine has for the addresses of the tabs. They do not sync. `None` until the engine finds one.
pub(super) type Favicons = HashMap<String, Option<Arc<Image>>>;

struct ListedMachine<'a> {
    id: &'a str,
    machine: &'a Machine,
    is_folded: bool,
    /// The tabs that match the query, with their indexes.
    tabs: Vec<(usize, &'a SyncedTab)>,
}

impl ListedMachine<'_> {
    fn shown_tabs(&self) -> &[(usize, &SyncedTab)] {
        if self.is_folded { &[] } else { &self.tabs }
    }
}

#[cfg(test)]
impl TabView {
    pub(in crate::browser) fn has_favicon(&self, url: &str) -> bool {
        self.favicons.get(url).is_some_and(Option::is_some)
    }
}

/// `None` when this machine does not sync.
pub(super) fn count(cx: &App) -> Option<usize> {
    let machines = SyncClient::other_machines(cx);
    (!needs_code(cx)).then(|| machines.iter().map(|(_, machine)| machine.tabs.len()).sum())
}

/// Whether there are tabs to list and search. If not, a message shows in their place.
pub(super) fn has_list(cx: &App) -> bool {
    !needs_code(cx) && !SyncClient::other_machines(cx).is_empty()
}

impl Browser {
    /// The other machines can have changed since the last sync.
    pub(super) fn other_devices_shown(&mut self, cx: &mut Context<Self>) {
        SyncClient::start(cx);
        self.query_synced_favicons(cx);
    }

    pub(in crate::browser) fn synced_tabs_changed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .tab_view
            .as_ref()
            .is_some_and(|view| view.mode == Mode::OtherDevices)
        {
            self.query_synced_favicons(cx);
            self.fit_tab_view_focus(window, cx);
        }
    }

    fn query_synced_favicons(&mut self, cx: &App) {
        let (Some(view), Some(engine)) = (&mut self.tab_view, &self.engine) else {
            return;
        };
        for (_, machine) in SyncClient::other_machines(cx) {
            for tab in &machine.tabs {
                if !view.favicons.contains_key(&tab.url) {
                    view.favicons.insert(tab.url.clone(), None);
                    engine.query_site_details(&tab.url);
                }
            }
        }
    }

    pub(in crate::browser) fn synced_favicon_arrived(
        &mut self,
        address: &str,
        page: Option<&HistoryPage>,
        cx: &mut Context<Self>,
    ) {
        if let Some(favicon) = self
            .tab_view
            .as_mut()
            .and_then(|view| view.favicons.get_mut(address))
            && let Some(png) = page.and_then(|page| page.favicon_png.clone())
        {
            let png = shrink_favicon_png(png, SMALL_FAVICON);
            *favicon = Some(Arc::new(Image::from_bytes(ImageFormat::PNG, png)));
            cx.notify();
        }
    }

    /// The name of a machine or a group finds its tabs. A search also finds the tabs of a folded machine.
    fn listed_machines<'a>(&self, view: &TabView, cx: &'a App) -> Vec<ListedMachine<'a>> {
        let words = search_words(&view.query, cx);
        SyncClient::other_machines(cx)
            .into_iter()
            .map(|(id, machine)| ListedMachine {
                id,
                machine,
                is_folded: words.is_empty() && self.folded_machines.contains(id),
                tabs: machine
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, tab)| {
                        let group = machine.group_of(tab).map_or("", |group| &group.name);
                        matches_query(&words, &[&tab.title, &tab.url, group, &machine.name])
                    })
                    .collect(),
            })
            .filter(|listed| words.is_empty() || !listed.tabs.is_empty())
            .collect()
    }

    /// `None` until the user selects a tab or searches.
    fn selected_synced_tab(&self, cx: &App) -> Option<SyncedTabId> {
        let view = self.tab_view.as_ref()?;
        let selected = view.selected_synced.as_ref()?;
        let is_shown = self.listed_machines(view, cx).iter().any(|listed| {
            let mut tabs = listed.shown_tabs().iter();
            listed.id == selected.0 && tabs.any(|(index, _)| *index == selected.1)
        });
        is_shown.then(|| selected.clone())
    }

    fn shown_synced_tabs(&self, cx: &App) -> Vec<SyncedTabId> {
        let Some(view) = &self.tab_view else {
            return Vec::new();
        };
        self.listed_machines(view, cx)
            .iter()
            .flat_map(|listed| {
                let tabs = listed.shown_tabs().iter();
                tabs.map(|(index, _)| (listed.id.to_owned(), *index))
            })
            .collect()
    }

    fn select_synced_tab(&mut self, tab: Option<SyncedTabId>, cx: &mut Context<Self>) {
        let Some(view) = &self.tab_view else {
            return;
        };
        // Each machine has a row above its tabs.
        let mut row = 0;
        for listed in self.listed_machines(view, cx) {
            row += 1;
            for (index, _) in listed.shown_tabs() {
                if tab
                    .as_ref()
                    .is_some_and(|(id, selected)| id == listed.id && selected == index)
                {
                    view.scroll.scroll_to_item(row);
                }
                row += 1;
            }
        }
        if let Some(view) = &mut self.tab_view {
            view.selected_synced = tab;
        }
        cx.notify();
    }

    pub(super) fn synced_search_changed(&mut self, cx: &mut Context<Self>) {
        let searches = self
            .tab_view
            .as_ref()
            .is_some_and(|view| !search_words(&view.query, cx).is_empty());
        let first_match = searches
            .then(|| self.shown_synced_tabs(cx).into_iter().next())
            .flatten();
        self.select_synced_tab(first_match, cx);
    }

    pub(super) fn move_synced_selection(&mut self, offset: isize, cx: &mut Context<Self>) {
        let tabs = self.shown_synced_tabs(cx);
        if tabs.is_empty() {
            return;
        }
        let selected = self
            .selected_synced_tab(cx)
            .and_then(|selected| tabs.iter().position(|tab| *tab == selected));
        let row = match selected {
            Some(row) => (row as isize + offset).rem_euclid(tabs.len() as isize) as usize,
            None if offset > 0 => 0,
            None => tabs.len() - 1,
        };
        self.select_synced_tab(Some(tabs[row].clone()), cx);
    }

    pub(super) fn open_selected_synced_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, index)) = self.selected_synced_tab(cx) else {
            return;
        };
        let url = SyncClient::other_machines(cx)
            .into_iter()
            .find(|(other, _)| *other == id)
            .and_then(|(_, machine)| Some(machine.tabs.get(index)?.url.clone()));
        if let Some(url) = url {
            self.open_synced_tab(&url, false, window, cx);
        }
    }

    /// In the background, the panel stays open for more tabs.
    fn open_synced_tab(
        &mut self,
        url: &str,
        background: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !background {
            self.close_tab_view(cx);
        }
        let options = OpenTab {
            background,
            ..Default::default()
        };
        self.open_tab_with(url, options, window, cx);
    }

    fn toggle_machine_folded(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.folded_machines.remove(id) {
            self.folded_machines.insert(id.to_owned());
        }
        cx.notify();
    }

    pub(super) fn render_other_devices(
        &self,
        view: &TabView,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !has_list(cx) {
            return vec![self.render_no_devices(view, theme, cx)];
        }
        let selected = self.selected_synced_tab(cx);
        let can_fold = search_words(&view.query, cx).is_empty();
        let mut rows = Vec::new();
        for listed in self.listed_machines(view, cx) {
            rows.push(self.render_machine(&listed, can_fold, theme, cx));
            for (index, tab) in listed.shown_tabs() {
                let is_selected = selected
                    .as_ref()
                    .is_some_and(|(id, selected)| id == listed.id && selected == index);
                let id = (listed.id, *index);
                rows.push(self.render_synced_tab(
                    view,
                    id,
                    listed.machine,
                    tab,
                    is_selected,
                    theme,
                    cx,
                ));
            }
        }
        self.render_searched_list(view, rows, NO_MATCH, theme)
    }

    fn render_no_devices(&self, view: &TabView, theme: Theme, cx: &Context<Self>) -> AnyElement {
        let (title, text, button) = if needs_code(cx) {
            (
                "See the tabs from your other devices",
                "Set up Lazybird Sync to see the tabs that are open on your other devices.",
                "Set Up Lazybird Sync",
            )
        } else {
            (
                "No other devices yet",
                "Set up more devices with Lazybird Sync to see their tabs here.",
                "Open Lazybird Sync",
            )
        };
        div()
            .debug_selector(|| "tab-view-no-devices".into())
            .track_focus(&view.message_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.focus_page(window, cx);
                }
            }))
            .px_8()
            .py(px(48.))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .text_center()
            .child(
                Icon::new(IconName::MonitorSmartphone)
                    .size(px(28.))
                    .text_color(theme.muted_text),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .max_w(px(360.))
                    .text_color(theme.muted_text)
                    .child(text),
            )
            .child(
                div().pt_2().child(
                    Button::new("tab-view-open-sync")
                        .debug_selector(|| "tab-view-open-sync".into())
                        .label(button)
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.show_sync(&ShowSync, window, cx)
                        })),
                ),
            )
            .into_any_element()
    }

    fn render_machine(
        &self,
        listed: &ListedMachine,
        can_fold: bool,
        theme: Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let name = SharedString::from(listed.machine.name.clone());
        let id = listed.id.to_owned();
        div()
            .id(SharedString::from(format!("synced-machine-{id}")))
            .debug_selector({
                let name = name.clone();
                move || format!("synced-machine: {name}")
            })
            .flex_none()
            .h(px(ROW_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_2p5()
            .rounded_md()
            .child(
                div().w(px(16.)).flex_none().child(
                    Icon::new(if listed.is_folded {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(14.))
                    .text_color(theme.muted_text),
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(theme.muted_text)
                    .child(listed.tabs.len().to_string()),
            )
            .when(can_fold, |this| {
                this.hover(|this| this.bg(theme.hover.opacity(0.6)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_machine_folded(&id, cx)
                    }))
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_synced_tab(
        &self,
        view: &TabView,
        (machine_id, index): (&str, usize),
        machine: &Machine,
        tab: &SyncedTab,
        is_selected: bool,
        theme: Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let row = SharedString::from(format!("synced-tab-{machine_id}-{index}"));
        let url = SharedString::from(tab.url.clone());
        let title = if tab.title.trim().is_empty() {
            url.clone()
        } else {
            tab.title.clone().into()
        };
        let group = machine.group_of(tab).map(|group| {
            let name = if group.name.is_empty() {
                "Unnamed group".into()
            } else {
                group.name.clone().into()
            };
            group_mark(
                format!("{row}-group").into(),
                format!("synced-group: {url}").into(),
                name,
                GroupColor::from_name(&group.color),
            )
        });
        let icon = match view.favicons.get(&tab.url) {
            Some(Some(favicon)) => img(favicon.clone())
                .flex_none()
                .size(px(16.))
                .into_any_element(),
            _ => tab_icon(None, TabIconLook::Loaded, theme),
        };
        let end = if tab.pinned {
            pin_mark(theme)
                .debug_selector({
                    let url = url.clone();
                    move || format!("synced-pin: {url}")
                })
                .into_any_element()
        } else {
            div().flex_none().size(px(20.)).into_any_element()
        };

        div()
            .id(row)
            .debug_selector({
                let url = url.clone();
                move || format!("synced-tab: {url}")
            })
            .flex_none()
            .h(px(ROW_HEIGHT))
            .pl_2()
            .pr_1p5()
            .flex()
            .items_center()
            .gap_2p5()
            .rounded_md()
            .when(is_selected, |this| this.bg(theme.hover))
            .when(!is_selected, |this| {
                this.hover(|this| this.bg(theme.hover.opacity(0.6)))
            })
            .child(icon)
            .child(row_title(title, false, group))
            .child(row_site(site_of(&url).to_owned().into(), theme))
            .child(end)
            .on_click(cx.listener({
                let url = url.clone();
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    let background = chosen_for_new_tab(window, cx);
                    this.open_synced_tab(&url, background, window, cx)
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    this.open_synced_tab(&url, true, window, cx)
                }),
            )
            .into_any_element()
    }

    /// The message has no field for the keyboard, and without the keyboard the panel would not hear Escape.
    pub(super) fn fit_tab_view_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.tab_view else {
            return;
        };
        let query = view.query.focus_handle(cx);
        let shows_message = view.mode == Mode::OtherDevices && !has_list(cx);
        if shows_message && query.is_focused(window) {
            window.focus(&view.message_focus, cx);
        } else if !shows_message && view.message_focus.is_focused(window) {
            window.focus(&query, cx);
        }
    }
}
