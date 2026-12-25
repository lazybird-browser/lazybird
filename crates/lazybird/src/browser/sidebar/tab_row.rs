use super::*;

/// The default sidebar width holds five tiles in a row.
/// The narrowest a pinned tab gets in the sidebar. Pinned tabs share the sidebar's width evenly, in as many columns as
/// fit at this width.
const PINNED_TILE_MIN_WIDTH: f32 = 40.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TabRow {
    Alone,
    /// The tab shares its row with the other tab of the split.
    InSplit,
}

impl Browser {
    pub(super) fn render_tab(
        &self,
        tab: &Tab,
        row: TabRow,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let is_active = self.active_tab == Some(id);
        let in_split = row == TabRow::InSplit;
        let title = self.shown_tab_title(tab);
        let dragged = DraggedTab::new(
            id,
            title.clone(),
            tab.favicon.clone(),
            theme,
            self.sidebar_width,
        );
        let drop_color = tab
            .group
            .and_then(|group| self.group(group))
            .map_or(theme.accent, |group| group.color.hsla());
        let drop_place = self
            .tab_drop_hint
            .filter(|(tab, _)| *tab == id && cx.has_active_drag())
            .map(|(_, place)| place);

        div()
            .id(("tab", id))
            .debug_selector(move || format!("tab-{id}"))
            .group("tab")
            .relative()
            .when(!in_split, |this| this.flex_none().px_2())
            .when(in_split, |this| {
                this.flex_1()
                    .min_w_0()
                    .px_1p5()
                    .border_1()
                    .border_color(if is_active {
                        theme.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!is_active, |this| this.text_color(theme.muted_text))
            })
            .h(px(TAB_HEIGHT))
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .when(is_active, |this| this.bg(theme.selected).shadow_sm())
            .when(!is_active, |this| {
                this.hover(|this| {
                    this.bg(if in_split {
                        theme.selected
                    } else {
                        theme.hover
                    })
                })
            })
            .on_drag(dragged, |dragged, grab, _, cx| dragged.start(grab, cx))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                    let position = event.event.position;
                    let bounds = event.bounds;
                    let dragged = event.drag(cx).tab;
                    let place = (bounds.contains(&position) && dragged != id).then(|| {
                        let fraction = (position.y - bounds.top()) / bounds.size.height;
                        // The other tab of the split trades places with this one.
                        if this.are_split_partners(dragged, id) {
                            DropPlace::Into
                        } else if fraction < 0.3 {
                            DropPlace::Before
                        } else if fraction > 0.7 {
                            DropPlace::After
                        } else {
                            DropPlace::Into
                        }
                    });
                    let hint = this.tab_drop_hint;
                    match place {
                        Some(place) if hint != Some((id, place)) => {
                            this.tab_drop_hint = Some((id, place));
                            cx.notify();
                        }
                        None if hint.is_some_and(|(tab, _)| tab == id) => {
                            this.tab_drop_hint = None;
                            cx.notify();
                        }
                        _ => {}
                    }
                }),
            )
            .when(drop_place == Some(DropPlace::Into), |this| {
                this.border_1().border_color(drop_color)
            })
            .when_some(
                drop_place.filter(|place| *place != DropPlace::Into),
                |this, place| {
                    this.child(
                        div()
                            .absolute()
                            .left_1()
                            .right_1()
                            .h(px(2.))
                            .rounded_full()
                            .bg(drop_color)
                            .when(place == DropPlace::Before, |this| this.top(px(-2.)))
                            .when(place == DropPlace::After, |this| this.bottom(px(-2.))),
                    )
                },
            )
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                let place = this
                    .tab_drop_hint
                    .take()
                    .filter(|(tab, _)| *tab == id)
                    .map(|(_, place)| place);
                if this.are_split_partners(dragged.tab, id) {
                    this.swap_split_sides(id, window, cx);
                    return;
                }
                // Before or after either tab of a split's row is before or after the whole row. On a tab of the row, the
                // dropped tab takes its place in the split.
                let split = in_split
                    .then(|| this.split_of(id).map(|split| (split.left, split.right)))
                    .flatten();
                match (place, split) {
                    (Some(DropPlace::Before), Some((left, _))) => {
                        this.drop_tab_beside(dragged.tab, left, false, cx)
                    }
                    (Some(DropPlace::After), Some((_, right))) => {
                        this.drop_tab_beside(dragged.tab, right, true, cx)
                    }
                    (_, Some(_)) => this.replace_in_split(id, dragged.tab, window, cx),
                    (Some(DropPlace::Before), None) => {
                        this.drop_tab_beside(dragged.tab, id, false, cx)
                    }
                    (Some(DropPlace::After), None) => {
                        this.drop_tab_beside(dragged.tab, id, true, cx)
                    }
                    (_, None) => this.drop_tab_on_tab(dragged.tab, id, window, cx),
                }
            }))
            .child(self.tab_bounds_recorder(id))
            .child(tab_icon(tab.favicon.clone(), TabIconLook::of(tab), theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(title),
            )
            .children(self.render_tab_indicators(tab, theme, cx))
            .when(!in_split && self.split_of(id).is_some(), |this| {
                this.child(
                    gpui_component::Icon::new(gpui_kit_assets::IconName::Columns2)
                        .size(px(13.))
                        .text_color(theme.accent),
                )
            })
            .child(
                div()
                    .id(("close-tab", id))
                    .debug_selector(move || format!("close-tab-{id}"))
                    .flex_none()
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .text_color(theme.muted_text)
                    .invisible()
                    .group_hover("tab", |this| this.visible())
                    .when(is_active, |this| this.visible())
                    .hover(|this| this.bg(theme.hover).text_color(theme.text))
                    .child("×")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(id, window, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_tab(id, window, cx);
                this.focus_active_tab(window, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.close_tab(id, window, cx)),
            )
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

    pub(super) fn pinned_columns(&self, count: usize) -> u16 {
        let width = self.sidebar_width - 2. * TAB_LIST_PADDING;
        let fit = ((width + PINNED_TILE_GAP) / (PINNED_TILE_MIN_WIDTH + PINNED_TILE_GAP)).floor()
            as usize;
        fit.clamp(1, count.max(1)) as u16
    }

    /// Draws a pinned tab `width` wide, or as wide as its column when `width` is `None`.
    pub(in crate::browser) fn render_pinned_tab(
        &self,
        tab: &Tab,
        width: Option<f32>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let is_active = self.active_tab == Some(id);
        let title = self.shown_tab_title(tab);
        let dragged = DraggedTab::new(id, title, tab.favicon.clone(), theme, self.sidebar_width);
        div()
            .id(("pinned-tab", id))
            .debug_selector(move || format!("pinned-tab-{id}"))
            .relative()
            .flex_none()
            .map(|this| match width {
                Some(width) => this.w(px(width)),
                None => this.w_full(),
            })
            .h(px(TAB_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .bg(theme.hover.opacity(0.5))
            .when(is_active, |this| this.bg(theme.selected).shadow_sm())
            .when(!is_active, |this| this.hover(|this| this.bg(theme.hover)))
            .child(self.tab_bounds_recorder(id))
            .child(self.render_badged_tab_icon(tab, theme, cx))
            .on_drag(dragged, |dragged, grab, _, cx| dragged.start(grab, cx))
            .drag_over::<DraggedTab>(move |style, _, _, _| {
                style.border_1().border_color(theme.accent)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab_on_pinned_tab(dragged.tab, id, cx)
            }))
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

    pub(in crate::browser) fn render_badged_tab_icon(
        &self,
        tab: &Tab,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .relative()
            .size(px(16.))
            .flex()
            .items_center()
            .child(tab_icon(tab.favicon.clone(), TabIconLook::of(tab), theme))
            .children(self.render_tab_icon_badge(tab, theme, cx))
            .into_any_element()
    }
}
