//! The picker works like Zed's theme selector. The chrome shows the selected theme while the user moves through the
//! list. Enter keeps the theme only for the appearance that the chrome is in. Escape goes back to the theme from
//! before. Its second page finds more themes among Zed's extensions.

use gpui::{
    AnyElement, Context, Entity, Focusable as _, ScrollHandle, SharedString, Subscription, Window,
    anchored, deferred, div, point, prelude::*, px,
};
use gpui_component::{
    Icon,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use super::{
    BrowseThemes, Browser, SelectTheme,
    theme_browser::{ThemeBrowser, ThemeBrowserEvent},
};
use crate::theme::{Theme, ThemeEntry};

const PICKER_WIDTH: f32 = 520.;
const ROW_HEIGHT: f32 = 30.;
const LIST_MAX_HEIGHT: f32 = 420.;
const ZED_PAGE_HEIGHT: f32 = 560.;
/// The picker's distance from the top of the window.
const PICKER_TOP: f32 = 56.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    /// The themes that Lazybird has.
    Themes,
    /// The themes of Zed's extensions.
    Zed,
}

pub(super) struct ThemePicker {
    page: Page,
    query: Entity<InputState>,
    /// An index into the themes that match the query, not into all themes.
    selected: usize,
    /// Escape goes back to this theme.
    original: SharedString,
    scroll: ScrollHandle,
    /// The theme that the window shows while the user tries it.
    previewed: Option<Theme>,
    /// The page of Zed's themes stays while the picker is open, so going back and forth keeps its search, and an
    /// install that the user started keeps the theme.
    zed: Option<Entity<ThemeBrowser>>,
    _subscriptions: Vec<Subscription>,
}

impl Browser {
    /// Goes back to the list from the page of Zed's themes.
    pub(super) fn toggle_theme_picker(
        &mut self,
        _: &SelectTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.theme_picker.as_ref().map(|picker| picker.page) {
            None => self.open_theme_picker(window, cx),
            Some(Page::Zed) => self.show_theme_list(window, cx),
            Some(Page::Themes) => self.close_theme_picker(false, window, cx),
        }
    }

    pub(super) fn browse_zed_themes(
        &mut self,
        _: &BrowseThemes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.theme_picker.as_ref().map(|picker| picker.page) {
            None => {
                self.open_theme_picker(window, cx);
                self.show_zed_themes(window, cx);
            }
            Some(Page::Themes) => self.show_zed_themes(window, cx),
            Some(Page::Zed) => self.close_theme_picker(false, window, cx),
        }
    }

    fn open_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Select a theme\u{2026}"));
        let subscription = cx.subscribe_in(
            &query,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if let Some(picker) = &mut this.theme_picker {
                        picker.selected = 0;
                    }
                    this.preview_selected_theme(window, cx);
                }
                InputEvent::PressEnter { .. } => this.close_theme_picker(true, window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        window.focus(&query.focus_handle(cx), cx);

        let original = self.chosen_theme_name(window);
        self.theme_picker = Some(ThemePicker {
            page: Page::Themes,
            query,
            selected: 0,
            original,
            scroll: ScrollHandle::new(),
            previewed: None,
            zed: None,
            _subscriptions: vec![subscription],
        });
        self.select_chosen_theme(window, cx);
        cx.notify();
    }

    /// Selects the theme that the window has, and shows it.
    fn select_chosen_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.chosen_theme_name(window);
        let Some(picker) = &self.theme_picker else {
            return;
        };
        let selected = self
            .matching_themes(&picker.query.read(cx).value())
            .iter()
            .position(|entry| entry.name == chosen)
            .unwrap_or(0);
        if let Some(picker) = &mut self.theme_picker {
            picker.selected = selected;
            picker.scroll.scroll_to_item(selected);
            picker.previewed = None;
        }
        self.update_theme(window, cx);
    }

    fn show_zed_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.theme_picker.is_none() {
            return;
        }
        let zed = match self
            .theme_picker
            .as_ref()
            .and_then(|picker| picker.zed.clone())
        {
            Some(zed) => zed,
            None => {
                let (colors, kept) = (self.theme, self.chosen_theme_name(window));
                let zed = cx.new(|cx| ThemeBrowser::new(colors, kept, window, cx));
                let subscription = cx.subscribe_in(&zed, window, Self::on_zed_theme_event);
                if let Some(picker) = &mut self.theme_picker {
                    picker.zed = Some(zed.clone());
                    picker._subscriptions.push(subscription);
                }
                zed
            }
        };
        if let Some(picker) = &mut self.theme_picker {
            picker.page = Page::Zed;
            picker.previewed = None;
        }
        // The list's selection may have changed the window's theme.
        self.update_theme(window, cx);
        window.focus(&zed.focus_handle(cx), cx);
        cx.notify();
    }

    fn show_theme_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.theme_picker else {
            return;
        };
        picker.page = Page::Themes;
        let query = picker.query.clone();
        if let Some(zed) = picker.zed.clone() {
            zed.update(cx, |zed, cx| zed.stop_trying(cx));
        }
        // The user may have kept a theme on the other page.
        self.select_chosen_theme(window, cx);
        window.focus(&query.focus_handle(cx), cx);
        cx.notify();
    }

    fn on_zed_theme_event(
        &mut self,
        _: &Entity<ThemeBrowser>,
        event: &ThemeBrowserEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ThemeBrowserEvent::Try(theme) => {
                if let Some(picker) = &mut self.theme_picker {
                    picker.previewed = *theme;
                }
                self.update_theme(window, cx);
            }
            ThemeBrowserEvent::Keep(name) => {
                if let Some(picker) = &mut self.theme_picker {
                    picker.previewed = None;
                    picker.original = name.clone();
                }
                self.keep_theme(name, window, cx);
                self.update_theme(window, cx);
            }
            ThemeBrowserEvent::Back => self.show_theme_list(window, cx),
        }
    }

    /// The theme that the window shows while the user tries it in the picker.
    pub(super) fn previewed_theme(&self) -> Option<Theme> {
        self.theme_picker.as_ref()?.previewed
    }

    /// Gives the page of Zed's themes the window's colors.
    pub(super) fn sync_theme_picker_colors(&self, theme: Theme, cx: &mut Context<Self>) {
        if let Some(zed) = self
            .theme_picker
            .as_ref()
            .and_then(|picker| picker.zed.as_ref())
        {
            zed.update(cx, |zed, cx| {
                zed.colors = theme;
                cx.notify();
            });
        }
    }

    fn matching_themes(&self, query: &str) -> Vec<&ThemeEntry> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.themes
            .entries
            .iter()
            .filter(|entry| {
                let haystack = format!("{} {}", entry.name, entry.family).to_lowercase();
                words.iter().all(|word| haystack.contains(word))
            })
            .collect()
    }

    fn selected_theme(&self, cx: &gpui::App) -> Option<SharedString> {
        let picker = self.theme_picker.as_ref()?;
        let query = picker.query.read(cx).value();
        self.matching_themes(&query)
            .get(picker.selected)
            .map(|entry| entry.name.clone())
    }

    fn preview_selected_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(name) = self.selected_theme(cx) {
            let theme = self.theme_named(&name, window);
            if let Some(picker) = &mut self.theme_picker {
                picker.previewed = Some(theme);
            }
            self.update_theme(window, cx);
        }
    }

    fn move_theme_selection(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self
            .theme_picker
            .as_ref()
            .filter(|picker| picker.page == Page::Themes)
        else {
            return;
        };
        let count = self.matching_themes(&picker.query.read(cx).value()).len();
        if count == 0 {
            return;
        }
        let selected = (picker.selected as isize + offset).rem_euclid(count as isize) as usize;
        if let Some(picker) = &mut self.theme_picker {
            picker.selected = selected;
            picker.scroll.scroll_to_item(selected);
        }
        self.preview_selected_theme(window, cx);
        cx.notify();
    }

    fn close_theme_picker(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = if keep { self.selected_theme(cx) } else { None };
        let Some(picker) = self.theme_picker.take() else {
            return;
        };
        if let Some(name) = chosen
            && name != picker.original
        {
            self.keep_theme(&name, window, cx);
        }
        self.update_theme(window, cx);
        window.focus(&self.page_focus, cx);
        cx.notify();
    }

    pub(super) fn render_theme_picker(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.theme_picker.as_ref()?;
        let viewport = window.viewport_size();
        let position = point(
            ((viewport.width - px(PICKER_WIDTH)) / 2.).max(px(8.)),
            px(PICKER_TOP),
        );
        let available_height = (viewport.height - px(PICKER_TOP + 8.)).max(px(200.));

        let container = div()
            .id("theme-picker")
            .debug_selector(|| "theme-picker".into())
            .occlude()
            .w(px(PICKER_WIDTH))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_xl()
            .text_color(theme.text)
            .key_context("ThemePicker")
            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                this.close_theme_picker(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &input::MoveUp, window, cx| {
                this.move_theme_selection(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &input::MoveDown, window, cx| {
                this.move_theme_selection(1, window, cx)
            }))
            .on_mouse_down_out(
                cx.listener(|this, _, window, cx| this.close_theme_picker(false, window, cx)),
            );

        let container = match (picker.page, &picker.zed) {
            (Page::Zed, Some(zed)) => container
                .h(px(ZED_PAGE_HEIGHT).min(available_height))
                .child(zed.clone()),
            _ => container
                .max_h(px(LIST_MAX_HEIGHT).min(available_height))
                .children(self.render_theme_list(picker, theme, window, cx)),
        };

        Some(
            deferred(anchored().position(position).child(container))
                .with_priority(3)
                .into_any_element(),
        )
    }

    fn render_theme_list(
        &self,
        picker: &ThemePicker,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 3] {
        let query = picker.query.read(cx).value();
        let entries = self.matching_themes(&query);
        let current = self.chosen_theme_name(window);

        let rows = entries.iter().enumerate().map(|(index, entry)| {
            let is_selected = index == picker.selected;
            div()
                .id(("theme", index))
                .h(px(ROW_HEIGHT))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .when(is_selected, |this| this.bg(theme.accent.opacity(0.2)))
                .when(!is_selected, |this| this.hover(|this| this.bg(theme.hover)))
                .child(
                    div()
                        .w(px(16.))
                        .flex_none()
                        .text_color(theme.accent)
                        .when(entry.name == current, |this| {
                            this.child(Icon::new(IconName::Check).size(px(14.)))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(theme.muted_text)
                        .child(entry.family.clone()),
                )
                .child(
                    div().flex_none().text_color(theme.muted_text).child(
                        Icon::new(if entry.is_dark {
                            IconName::Moon
                        } else {
                            IconName::Sun
                        })
                        .size(px(12.)),
                    ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(picker) = &mut this.theme_picker {
                        picker.selected = index;
                    }
                    this.close_theme_picker(true, window, cx);
                }))
        });

        [
            div()
                .p_2()
                .border_b_1()
                .border_color(theme.border)
                .child(Input::new(&picker.query).h(px(30.)).bordered(false))
                .into_any_element(),
            div()
                .id("theme-list")
                .debug_selector(|| "theme-list".into())
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&picker.scroll)
                .p_1()
                .flex()
                .flex_col()
                .children(rows)
                .when(entries.is_empty(), |this| {
                    this.child(
                        div()
                            .p_3()
                            .text_color(theme.muted_text)
                            .child("No themes match."),
                    )
                })
                .into_any_element(),
            div()
                .id("browse-zed-themes")
                .debug_selector(|| "browse-zed-themes".into())
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_2()
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(12.))
                .text_color(theme.accent)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover))
                .child(Icon::new(IconName::Search).size(px(12.)))
                .child("Browse Zed themes\u{2026}")
                .on_click(cx.listener(|this, _, window, cx| this.show_zed_themes(window, cx)))
                .into_any_element(),
        ]
    }
}
