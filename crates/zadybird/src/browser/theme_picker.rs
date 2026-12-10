//! The theme picker, as Zed's theme selector: a list of every theme to filter by typing, which shows the chrome in the
//! theme under the selection as the user moves through them. Enter keeps it, for the appearance the chrome is in;
//! Escape goes back to the theme that was chosen before.

use gpui::{
    AnyElement, Context, Entity, Focusable as _, ScrollHandle, SharedString, Subscription, Window,
    anchored, deferred, div, point, prelude::*, px,
};
use gpui_component::{
    Icon,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use super::{Browser, SelectTheme};
use crate::theme::{Theme, ThemeEntry};

const PICKER_WIDTH: f32 = 480.;
const ROW_HEIGHT: f32 = 30.;

pub(super) struct ThemePicker {
    query: Entity<InputState>,
    /// The index, among the themes that match the query, of the one under the selection.
    selected: usize,
    /// The theme that was chosen when the picker opened, which Escape goes back to.
    original: SharedString,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl Browser {
    pub(super) fn toggle_theme_picker(
        &mut self,
        _: &SelectTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.theme_picker.is_some() {
            self.close_theme_picker(false, window, cx);
            return;
        }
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
        let selected = self
            .themes
            .entries
            .iter()
            .position(|entry| entry.name == original)
            .unwrap_or(0);
        let scroll = ScrollHandle::new();
        scroll.scroll_to_item(selected);
        self.theme_picker = Some(ThemePicker {
            query,
            selected,
            original,
            scroll,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// The themes whose name or family hold every word of the query.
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
            self.set_theme(theme, cx);
        }
    }

    fn move_theme_selection(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &self.theme_picker else {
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

    /// Closes the picker, keeping the theme under the selection for the chrome's appearance, or going back to the one
    /// that was chosen before.
    fn close_theme_picker(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = if keep { self.selected_theme(cx) } else { None };
        let Some(picker) = self.theme_picker.take() else {
            return;
        };
        if let Some(name) = chosen
            && name != picker.original
        {
            let name = name.to_string();
            if is_dark_appearance(self, window) {
                self.ui_state.borrow_mut().dark_theme = Some(name);
            } else {
                self.ui_state.borrow_mut().light_theme = Some(name);
            }
            self.save_ui_state(cx);
            // The other windows take the theme too.
            cx.defer(crate::hub::Hub::update_themes);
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
        let query = picker.query.read(cx).value();
        let entries = self.matching_themes(&query);
        let viewport = window.viewport_size();
        let position = point(
            ((viewport.width - px(PICKER_WIDTH)) / 2.).max(px(8.)),
            px(56.),
        );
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

        Some(
            deferred(
                anchored().position(position).child(
                    div()
                        .id("theme-picker")
                        .occlude()
                        .w(px(PICKER_WIDTH))
                        .max_h(px(420.))
                        .flex()
                        .flex_col()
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
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            this.close_theme_picker(false, window, cx)
                        }))
                        .child(
                            div()
                                .p_2()
                                .border_b_1()
                                .border_color(theme.border)
                                .child(Input::new(&picker.query).h(px(30.)).bordered(false)),
                        )
                        .child(
                            div()
                                .id("theme-list")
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
                                }),
                        )
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .border_t_1()
                                .border_color(theme.border)
                                .text_size(px(11.))
                                .text_color(theme.muted_text)
                                .child(
                                    "Zadybird reads Zed's themes: those in ~/.config/zed/themes, and those of \
                                     Zed's installed extensions.",
                                ),
                        ),
                ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }
}

fn is_dark_appearance(browser: &Browser, window: &Window) -> bool {
    crate::theme::appearance_is_dark(
        browser.appearance_settings.interface_theme,
        window.appearance(),
    )
}
