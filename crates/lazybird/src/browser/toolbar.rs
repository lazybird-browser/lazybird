use gpui::{AnyElement, AnyView, App, MouseButton, Window, canvas, div, prelude::*, px};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use super::{
    Browser, GoBack, GoForward, MAX_LOCATION_BAR_WIDTH, Reload, ReloadWithoutCache, ShowDownloads,
    Stop, TOOLBAR_DRAG_GAP, TOOLBAR_HEIGHT, TRAFFIC_LIGHTS_WIDTH, move_window,
};
use crate::theme::Theme;

impl Browser {
    pub(super) fn render_nav_buttons(&self, theme: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let tab = self.active_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let is_loading = tab.is_some_and(|tab| tab.is_loading);
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .child(
                toolbar_button("back", IconName::ArrowLeft, can_go_back, theme)
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            if event.modifiers().secondary(cx) && can_go_back {
                                this.open_history_neighbor_in_new_tab(true);
                            } else {
                                this.go_back(&GoBack, window, cx)
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, _| {
                            if can_go_back {
                                this.open_history_neighbor_in_new_tab(true);
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if can_go_back {
                                this.request_history_menu(true, event.position);
                            }
                        }),
                    ),
            )
            .child(
                toolbar_button("forward", IconName::ArrowRight, can_go_forward, theme)
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            if event.modifiers().secondary(cx) && can_go_forward {
                                this.open_history_neighbor_in_new_tab(false);
                            } else {
                                this.go_forward(&GoForward, window, cx)
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, _| {
                            if can_go_forward {
                                this.open_history_neighbor_in_new_tab(false);
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if can_go_forward {
                                this.request_history_menu(false, event.position);
                            }
                        }),
                    ),
            )
            .child(
                toolbar_button(
                    "reload",
                    if is_loading {
                        IconName::X
                    } else {
                        IconName::RotateCw
                    },
                    tab.is_some(),
                    theme,
                )
                .on_click(
                    cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if is_loading {
                            this.stop(&Stop, window, cx);
                        } else if event.modifiers().secondary(cx) {
                            this.duplicate_active_tab(window, cx);
                        } else if event.modifiers().shift {
                            this.reload_without_cache(&ReloadWithoutCache, window, cx);
                        } else {
                            this.reload(&Reload, window, cx);
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _, window, cx| this.duplicate_active_tab(window, cx)),
                ),
            )
    }

    fn duplicate_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab().filter(|tab| !tab.url.is_empty()) {
            self.duplicate_tab(tab.id, window, cx);
        }
    }

    pub(super) fn render_toolbar(
        &self,
        theme: Theme,
        under_tab_strip: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Under a tab strip, the strip has them.
        let window_controls = (!under_tab_strip)
            .then(|| self.render_window_controls(theme, window))
            .flatten();
        div()
            .id("toolbar")
            .h(px(TOOLBAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .when(window_controls.is_none(), |this| this.pr_2())
            .when(under_tab_strip, |this| this.pl_2())
            .bg(theme.chrome)
            .text_color(theme.text)
            .border_b_1()
            .border_color(theme.border)
            // The toolbar takes the place of the title bar. So a drag on the toolbar moves the window.
            .on_mouse_down(MouseButton::Left, move_window)
            // The location bar stays in the same place when the sidebar shows the list and when it shows the rail.
            .relative()
            .child(
                self.render_nav_buttons(theme, cx)
                    .when(!under_tab_strip, |this| this.pl(px(TRAFFIC_LIGHTS_WIDTH)))
                    .opacity(self.locked_opacity()),
            )
            // Keep the gaps on each side of the location bar empty. The user drags them to move the window.
            .child(div().flex_none().w(px(TOOLBAR_DRAG_GAP)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(MAX_LOCATION_BAR_WIDTH))
                    .flex()
                    .opacity(self.locked_opacity())
                    .child(self.location_bar.clone()),
            )
            .child(div().flex_none().w(px(TOOLBAR_DRAG_GAP)))
            .child(
                div()
                    .ml_auto()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .opacity(self.locked_opacity())
                    .children(self.render_extension_buttons(theme, cx)),
            )
            .children(self.render_welcome_lock("toolbar"))
            // Over the lock, so that the window can close while the welcome screen shows.
            .children(window_controls.map(|controls| div().h_full().ml_2().child(controls)))
    }

    pub(super) fn render_extension_buttons(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut buttons = self.render_extension_toolbar_buttons(theme, cx);
        // The open panel hangs from the button, also when there is nothing in it.
        if !self.downloads.read(cx).is_empty() || self.downloads_panel.is_some() {
            buttons.push(self.render_downloads_button(theme, cx));
        }
        buttons.push(self.render_screenshot_button(theme, cx));
        buttons.extend(self.render_app_menu_button(theme, cx));
        buttons
    }

    pub(super) fn render_downloads_button(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let progress = self.downloads.read(cx).active_progress();
        let bounds = self.downloads_button.clone();
        toolbar_button("downloads", IconName::Download, true, theme)
            .relative()
            .when(self.downloads_panel.is_some(), |this| this.bg(theme.hover))
            .child(
                canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .when(progress.is_some(), |this| this.text_color(theme.accent))
            .when(
                self.downloads_panel.is_none() && self.downloads.read(cx).has_finished_unseen(),
                |this| {
                    this.child(
                        div()
                            .debug_selector(|| "downloads-finished-dot".into())
                            .absolute()
                            .top(px(4.))
                            .right(px(4.))
                            .size(px(7.))
                            .rounded_full()
                            .bg(theme.accent)
                            .border_1()
                            .border_color(theme.chrome),
                    )
                },
            )
            .when_some(progress.flatten(), |this, progress| {
                this.child(
                    div()
                        .debug_selector(|| "downloads-progress".into())
                        .absolute()
                        .left(px(6.))
                        .bottom(px(3.))
                        .w(px(16.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(theme.border)
                        .child(
                            div()
                                .debug_selector(|| "downloads-progress-done".into())
                                .h_full()
                                .w(gpui::relative(progress))
                                .rounded_full()
                                .bg(theme.accent),
                        ),
                )
            })
            .on_click(
                cx.listener(|this, _, window, cx| this.show_downloads(&ShowDownloads, window, cx)),
            )
            .children(self.render_downloads_panel(self.theme, cx))
            .into_any_element()
    }
}

pub(super) const TOOLBAR_BUTTON_SIZE: f32 = 28.;

pub(super) fn tooltip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| gpui_component::tooltip::Tooltip::new(text).build(window, cx)
}

pub(super) fn toolbar_button(
    id: &'static str,
    icon: impl Into<Icon>,
    enabled: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || format!("{id}-button"))
        .size(px(TOOLBAR_BUTTON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .occlude()
        .when(enabled, |this| {
            this.text_color(theme.text)
                .hover(|this| this.bg(theme.hover))
        })
        .when(!enabled, |this| {
            this.text_color(theme.muted_text).opacity(0.5)
        })
        .child(Icon::new(icon).size(px(16.)))
}
