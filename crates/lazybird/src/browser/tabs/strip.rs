use gpui::{
    AnyElement, Context, ExternalPaths, MouseButton, SharedString, Window, div, prelude::*, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::browser::{
    Browser, NewTab, TRAFFIC_LIGHTS_WIDTH, Tab,
    sidebar::{DraggedTab, Segment, TabIconLook, tab_icon},
};
use crate::{
    engine::{HorizontalTabWidth, TabId},
    tab_groups::{GroupId, TabGroup},
    theme::Theme,
};

pub const TAB_STRIP_HEIGHT: f32 = 38.;
const STRIP_TAB_HEIGHT: f32 = 30.;
const MAX_TAB_WIDTH: f32 = 240.;
const PINNED_TAB_WIDTH: f32 = 40.;

impl Browser {
    pub(in crate::browser) fn drop_tab_before(
        &mut self,
        dragged: TabId,
        target: TabId,
        cx: &mut Context<Self>,
    ) {
        self.drop_tab_beside(dragged, target, false, cx);
    }

    pub(in crate::browser) fn drop_tab_beside(
        &mut self,
        dragged: TabId,
        target: TabId,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        if dragged == target {
            return;
        }
        if self.tab_is_pinned(target) {
            self.drop_tab_on_pinned_tab(dragged, target, cx);
            return;
        }
        let Some(group) = self
            .tabs
            .iter()
            .find(|tab| tab.id == target)
            .map(|tab| tab.group)
        else {
            return;
        };
        self.unpin_dragged_tab(dragged, cx);
        if let Some(tab) = self.tab_mut(dragged) {
            tab.group = group;
        }
        self.move_tab(dragged, |tabs| {
            tabs.iter()
                .position(|tab| tab.id == target)
                .map_or(tabs.len(), |index| index + usize::from(after))
        });
        self.prune_groups();
        cx.notify();
    }

    pub(in crate::browser) fn render_tab_strip(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let min_width = match self.tab_settings.horizontal_tab_width {
            HorizontalTabWidth::Small => 76.,
            HorizontalTabWidth::Medium => 120.,
            HorizontalTabWidth::Large => 180.,
        };

        let mut tabs = div()
            .id("strip-tabs")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_end()
            .gap_0p5()
            .overflow_x_scroll();
        for tab in self.tabs.iter().filter(|tab| tab.pinned) {
            tabs = tabs.child(self.render_strip_pinned_tab(tab, theme, cx));
        }
        for segment in self.segments() {
            match segment {
                Segment::Tab(tab) => {
                    tabs = tabs.child(self.render_strip_tab(tab, None, min_width, theme, cx));
                }
                Segment::Group(group, group_tabs) => {
                    tabs = tabs.child(self.render_strip_group(group, group_tabs.len(), cx));
                    for tab in group_tabs
                        .iter()
                        .filter(|tab| !group.collapsed || self.active_tab == Some(tab.id))
                    {
                        tabs = tabs.child(self.render_strip_tab(
                            tab,
                            Some(group),
                            min_width,
                            theme,
                            cx,
                        ));
                    }
                }
            }
        }
        tabs = tabs.child(
            div()
                .id("strip-new-tab")
                .debug_selector(|| "strip-new-tab".into())
                .opacity(self.locked_opacity())
                .flex_none()
                .mb(px(3.))
                .ml_1()
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .text_color(theme.muted_text)
                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                .child(Icon::new(IconName::Plus).size(px(15.)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx)))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _, window, cx| this.new_tab_with_selected_text(window, cx)),
                ),
        );

        let window_controls = self.render_window_controls(theme, window);
        div()
            .id("tab-strip")
            .debug_selector(|| "tab-strip".into())
            .h(px(TAB_STRIP_HEIGHT))
            .flex_none()
            .flex()
            .items_end()
            .pl(px(TRAFFIC_LIGHTS_WIDTH))
            .when(window_controls.is_none(), |this| this.pr_2())
            .bg(theme.sidebar)
            .text_color(theme.text)
            // The strip is the window's title bar. Without the strip, the toolbar is the title bar.
            .on_mouse_down(MouseButton::Left, crate::browser::move_window)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.show_tab_list_menu(window, cx)),
            )
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(theme.hover.opacity(0.5)))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                this.drop_tab_at_end(dragged.tab, cx)
            }))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(theme.hover.opacity(0.5)))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.open_files_dropped_on_tab_bar(files, window, cx)
            }))
            .relative()
            .child(
                div()
                    .flex_none()
                    .h_full()
                    .pl_1p5()
                    .pr_2()
                    .flex()
                    .items_center()
                    .opacity(self.locked_opacity())
                    .child(self.render_tab_view_button(theme, cx)),
            )
            .child(tabs)
            .children(self.render_welcome_lock("tab-strip"))
            // Over the lock, so that the window can close while the welcome screen shows.
            .children(window_controls.map(|controls| div().h_full().ml_2().child(controls)))
            .into_any_element()
    }

    fn render_strip_group(
        &self,
        group: &TabGroup,
        tab_count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: GroupId = group.id;
        let color = group.color.hsla();
        let is_editing = self
            .group_editor
            .as_ref()
            .is_some_and(|editor| editor.group == id);
        let name = group.display_name();
        let label: SharedString = if group.collapsed {
            format!("{name} \u{00b7} {tab_count}").into()
        } else {
            name
        };
        div()
            .id(("strip-group", id.0))
            .debug_selector(move || format!("strip-group-{}", id.0))
            .flex_none()
            .mb(px(4.))
            .ml_1()
            .max_w(px(160.))
            .h(px(22.))
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .bg(color)
            .text_color(gpui::white())
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(label)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .drag_over::<DraggedTab>(move |style, _, _, _| style.opacity(0.7))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                cx.stop_propagation();
                this.drop_tab_on_group(dragged.tab, id, cx)
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_group_collapsed(id, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.edit_group(id, window, cx)
                }),
            )
            .when(is_editing, |this| {
                this.child(self.render_group_editor(group, self.theme, cx))
            })
            .into_any_element()
    }

    fn render_strip_tab(
        &self,
        tab: &Tab,
        group: Option<&TabGroup>,
        min_width: f32,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let is_active = self.active_tab == Some(id);
        let theme = if is_active {
            theme.on_selected()
        } else {
            theme
        };
        let title = self.shown_tab_title(tab);
        let dragged = DraggedTab::new(id, title.clone(), tab.favicon.clone(), theme, MAX_TAB_WIDTH);
        let group_color = group.map(|group| group.color.hsla());

        div()
            .id(("strip-tab", id))
            .debug_selector(move || format!("strip-tab-{id}"))
            .group("strip-tab")
            .relative()
            .flex_1()
            .min_w(px(min_width))
            .max_w(px(MAX_TAB_WIDTH))
            .h(px(STRIP_TAB_HEIGHT))
            .pl_2()
            .pr_1()
            .flex()
            .items_center()
            .gap_2()
            .rounded_t_lg()
            .when(is_active, |this| this.bg(theme.chrome))
            .when(!is_active, |this| {
                this.mb(px(2.))
                    .rounded_b_lg()
                    .hover(|this| this.bg(theme.hover))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.tab_bounds_recorder(id))
            .child(tab_icon(tab.favicon.clone(), TabIconLook::of(tab), theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.))
                    .text_color(if is_active {
                        theme.text
                    } else {
                        theme.muted_text
                    })
                    .child(title),
            )
            .children(self.render_tab_indicators(tab, theme, cx))
            .child(
                div()
                    .id(("strip-close-tab", id))
                    .debug_selector(move || format!("strip-close-tab-{id}"))
                    .flex_none()
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .text_color(theme.muted_text)
                    .invisible()
                    .group_hover("strip-tab", |this| this.visible())
                    .when(is_active, |this| this.visible())
                    .hover(|this| this.bg(theme.hover).text_color(theme.text))
                    .child("\u{00d7}")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(id, window, cx);
                    })),
            )
            .when_some(group_color, |this, color| {
                this.child(
                    div()
                        .absolute()
                        .left_2()
                        .right_2()
                        .bottom_0()
                        .h(px(2.))
                        .rounded_full()
                        .bg(color),
                )
            })
            .on_drag(dragged, |dragged, grab, _, cx| dragged.start(grab, cx))
            .drag_over::<DraggedTab>(move |style, _, _, _| {
                style.border_l_2().border_color(theme.accent)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                cx.stop_propagation();
                if this.are_split_partners(dragged.tab, id) {
                    this.swap_split_sides(id, window, cx);
                } else {
                    this.drop_tab_before(dragged.tab, id, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_tab(id, window, cx);
                this.focus_active_tab(window, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.close_tab(id, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_tab_menu(id, window, cx)
                }),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.tab_hovered(id, *hovered, window, cx)
            }))
            .into_any_element()
    }

    fn render_strip_pinned_tab(
        &self,
        tab: &Tab,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let is_active = self.active_tab == Some(id);
        let theme = if is_active {
            theme.on_selected()
        } else {
            theme
        };
        div()
            .id(("strip-pinned-tab", id))
            .debug_selector(move || format!("strip-pinned-tab-{id}"))
            .flex_none()
            .w(px(PINNED_TAB_WIDTH))
            .h(px(STRIP_TAB_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded_t_lg()
            .when(is_active, |this| this.bg(theme.chrome))
            .when(!is_active, |this| {
                this.mb(px(2.))
                    .rounded_b_lg()
                    .hover(|this| this.bg(theme.hover))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.render_badged_tab_icon(tab, theme, cx))
            .drag_over::<DraggedTab>(move |style, _, _, _| {
                style.border_l_2().border_color(theme.accent)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                cx.stop_propagation();
                this.drop_tab_on_pinned_tab(dragged.tab, id, cx)
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_tab(id, window, cx);
                this.focus_active_tab(window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_tab_menu(id, window, cx)
                }),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.tab_hovered(id, *hovered, window, cx)
            }))
            .into_any_element()
    }
}
