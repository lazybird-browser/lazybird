use super::*;

pub const RAIL_WIDTH: f32 = 52.;
/// The pointer must rest on the rail for this time before the sidebar expands over the page.
pub(super) const PEEK_DELAY: Duration = Duration::from_millis(150);

impl Browser {
    pub(in crate::browser) fn rail_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if !self.tab_settings.vertical_tabs_expand_on_hover {
            return;
        }
        if !hovered {
            if !self.sidebar.peek {
                self.sidebar.peek_task = None;
            }
            return;
        }
        self.sidebar.peek_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PEEK_DELAY).await;
            this.update(cx, |this, cx| {
                this.sidebar.peek = true;
                this.sidebar.peek_count += 1;
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn end_peek(&mut self, cx: &mut Context<Self>) {
        // The group editor floats beside the sidebar. So the sidebar stays while the editor is open.
        if !self.sidebar.peek || self.group_editor.is_some() {
            return;
        }
        self.sidebar.peek = false;
        self.sidebar.peek_task = None;
        cx.notify();
    }

    /// GPUI gets no mouse events over the native view of the page. So a scrim covers the page, to find when the pointer
    /// leaves the list.
    pub(in crate::browser) fn render_sidebar_peek(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.sidebar.expanded || !self.sidebar.peek {
            return Vec::new();
        }
        let on_right = self.sidebar_on_right();
        vec![
            div()
                .id("sidebar-peek-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.end_peek(cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.end_peek(cx)),
                )
                .into_any_element(),
            div()
                .id("sidebar-peek")
                .debug_selector(|| "sidebar-peek".into())
                .absolute()
                .top_0()
                .when(on_right, |this| this.right_0().border_l_1())
                .when(!on_right, |this| this.left_0().border_r_1())
                .bottom_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .bg(theme.sidebar)
                .text_color(theme.text)
                .border_color(theme.border)
                .shadow_xl()
                .occlude()
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !*hovered {
                        this.end_peek(cx);
                    }
                }))
                .child(
                    div()
                        .w(px(self.sidebar.width))
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(self.render_tab_list(theme, cx))
                        .child(self.render_sidebar_footer(theme, cx)),
                )
                .with_animation(
                    ("sidebar-peek", self.sidebar.peek_count),
                    Animation::new(SIDEBAR_SLIDE).with_easing(ease_out_quint()),
                    {
                        let width = self.sidebar.width;
                        move |peek, delta| peek.w(px(RAIL_WIDTH + (width - RAIL_WIDTH) * delta))
                    },
                )
                .into_any_element(),
        ]
    }

    pub(super) fn render_rail(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut rail = div()
            .id("rail-tabs")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.rail_hovered(*hovered, cx)));

        let pinned: Vec<&Tab> = self.tabs.iter().filter(|tab| tab.pinned).collect();
        if !pinned.is_empty() {
            rail = rail
                .children(
                    pinned
                        .iter()
                        .map(|tab| self.render_pinned_tab(tab, Some(32.), theme, cx)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(24.))
                        .h(px(1.))
                        .my_1()
                        .bg(theme.border),
                );
        }

        for segment in self.segments() {
            match segment {
                Segment::Tab(tab) => rail = rail.child(self.render_rail_tab(tab, None, theme, cx)),
                Segment::Group(group, tabs) => {
                    let color = group.color.hsla();
                    let mut column = div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .py_1()
                        .rounded_lg()
                        .border_1()
                        .border_color(color.opacity(0.6))
                        .bg(color.opacity(0.08));
                    let shown = tabs
                        .iter()
                        .filter(|tab| !group.collapsed || self.active_tab == Some(tab.id));
                    for tab in shown {
                        column = column.child(self.render_rail_tab(tab, Some(group), theme, cx));
                    }
                    if group.collapsed {
                        column = column.child(div().size(px(8.)).my_1().rounded_full().bg(color));
                    }
                    rail = rail.child(column);
                }
            }
        }

        let tabs = rail
            .child(
                div()
                    .id("rail-new-tab")
                    .flex_none()
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_color(theme.muted_text)
                    .hover(|this| this.bg(theme.hover).text_color(theme.text))
                    .child("+")
                    .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx))),
            )
            // A press on the empty rest of the rail moves the window, as on the toolbar.
            .child(
                div()
                    .id("rail-end")
                    .flex_1()
                    .w_full()
                    .on_mouse_down(MouseButton::Left, crate::browser::move_window),
            );
        // The pointer on the footer does not open the sidebar over the page, which would cover the button under it.
        let footer = div()
            .flex_none()
            .w_full()
            .py(px((FOOTER_HEIGHT - TOOLBAR_BUTTON_SIZE) / 2.))
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .opacity(self.locked_opacity())
            .child(self.render_tab_view_button(theme, cx))
            .child(self.render_sidebar_toggle(theme, cx));
        div()
            .id("sidebar-rail")
            .w(px(RAIL_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .child(tabs)
            .child(footer)
            .into_any_element()
    }

    pub(super) fn render_rail_tab(
        &self,
        tab: &Tab,
        group: Option<&TabGroup>,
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
            .id(("rail-tab", id))
            .debug_selector(move || format!("rail-tab-{id}"))
            .flex_none()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .when(is_active, |this| {
                this.bg(theme.selected)
                    .text_color(theme.text)
                    .shadow_sm()
                    .when_some(group, |this, group| {
                        this.border_1().border_color(group.color.hsla())
                    })
            })
            .when(!is_active, |this| this.hover(|this| this.bg(theme.hover)))
            .child(self.render_badged_tab_icon(tab, theme, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_tab(id, window, cx);
                this.focus_active_tab(window, cx);
            }))
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.tab_hovered(id, *hovered, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_tab_menu(id, window, cx)
                }),
            )
            .into_any_element()
    }
}
