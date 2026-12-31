pub(super) mod groups;

use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    Anchor, Animation, AnimationExt as _, AnyElement, App, Context, Div, DragMoveEvent, Empty,
    Entity, ExternalPaths, MouseButton, MouseMoveEvent, PathBuilder, Pixels, Point, RenderImage,
    SharedString, Size, Task, Window, canvas, div, ease_out_quint, img, point, prelude::*, px,
    size,
};
use gpui_kit_assets::IconName;

mod drag;
mod rail;
mod tab_icon;
mod tab_row;

pub(super) use drag::DropPlace;
pub use drag::{DraggedSidebarEdge, DraggedTab};
pub use rail::RAIL_WIDTH;
pub(super) use tab_icon::{TabIconLook, tab_icon};
use tab_row::TabRow;

use super::{
    Browser, DEFAULT_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, NewTab, Tab,
    ToggleSidebar,
    toolbar::{TOOLBAR_BUTTON_SIZE, toolbar_button, tooltip},
};
use crate::{
    engine::TabId,
    tab_groups::{GroupId, TabGroup},
    theme::Theme,
};

const TAB_HEIGHT: f32 = 32.;
const PINNED_TILE_GAP: f32 = 4.;
/// The padding on each side of the sidebar's list of tabs: `p_2`.
const TAB_LIST_PADDING: f32 = 8.;
const SIDEBAR_SLIDE: Duration = Duration::from_millis(220);
const SIDEBAR_EDGE_FADE: Duration = Duration::from_millis(150);
const SIDEBAR_EDGE_OPACITY: f32 = 0.35;
pub(super) const FOOTER_HEIGHT: f32 = 40.;
/// The button that collapses the sidebar stays in the same place when the sidebar becomes the rail.
const FOOTER_PADDING: f32 = (RAIL_WIDTH - TOOLBAR_BUTTON_SIZE) / 2.;

pub(super) struct Sidebar {
    /// `true` shows the full list. `false` shows the rail of icons.
    pub(super) expanded: bool,
    pub(super) width: f32,
    /// The full list floats over the page while the pointer rests on the rail.
    pub(super) peek: bool,
    pub(super) peek_task: Option<Task<()>>,
    /// These counters are part of the IDs of the slide animations. So each change starts its slide again.
    pub(super) toggles: usize,
    peek_count: usize,
    edge_hovered: bool,
    edge_pressed: bool,
    /// Part of the ID of the edge's fade, so each time the edge lights up or goes dark the fade starts again.
    edge_fades: usize,
}

impl Sidebar {
    pub(super) fn new(expanded: bool, saved_width: Option<f32>) -> Self {
        Self {
            expanded,
            width: saved_width
                .unwrap_or(DEFAULT_SIDEBAR_WIDTH)
                .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH),
            peek: false,
            peek_task: None,
            toggles: 0,
            peek_count: 0,
            edge_hovered: false,
            edge_pressed: false,
            edge_fades: 0,
        }
    }
}

/// The tabs of a group are always next to each other in the list.
pub(super) enum Segment<'a> {
    Tab(&'a Tab),
    Group(&'a TabGroup, Vec<&'a Tab>),
}

impl Browser {
    pub(super) fn segments(&self) -> Vec<Segment<'_>> {
        let mut segments: Vec<Segment<'_>> = Vec::new();
        for tab in self.tabs.iter().filter(|tab| !tab.pinned) {
            match tab.group.and_then(|id| self.group(id)) {
                None => segments.push(Segment::Tab(tab)),
                Some(group) => match segments.last_mut() {
                    Some(Segment::Group(last, tabs)) if last.id == group.id => tabs.push(tab),
                    _ => segments.push(Segment::Group(group, vec![tab])),
                },
            }
        }
        segments
    }

    /// `event.bounds` are the bounds of the row under the toolbar. The sidebar starts at the edge of that row. So the
    /// distance from the pointer to that edge is the new width.
    pub(super) fn resize_sidebar(
        &mut self,
        event: &DragMoveEvent<DraggedSidebarEdge>,
        cx: &mut Context<Self>,
    ) {
        let width = if self.sidebar_on_right() {
            event.bounds.right() - event.event.position.x
        } else {
            event.event.position.x - event.bounds.left()
        };
        let width = f32::from(width)
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
            .round();
        if width != self.sidebar.width {
            self.sidebar.width = width;
            self.save_ui_state(cx);
            cx.notify();
        }
    }

    pub(super) fn render_sidebar(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let on_right = self.sidebar_on_right();
        let (content, from, to) = if self.sidebar.expanded {
            let list = div()
                .relative()
                .w(px(self.sidebar.width))
                .h_full()
                .flex()
                .flex_col()
                .when(self.toolbar_in_sidebar(), |this| {
                    this.child(self.render_sidebar_header(theme, cx))
                })
                .child(self.render_tab_list(theme, cx))
                .child(self.render_sidebar_footer(theme, cx))
                .child(self.render_sidebar_edge(theme, cx))
                .into_any_element();
            (list, RAIL_WIDTH, self.sidebar.width)
        } else {
            (self.render_rail(theme, cx), self.sidebar.width, RAIL_WIDTH)
        };
        let container = div()
            .id("sidebar")
            .flex_none()
            .h_full()
            .overflow_hidden()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .when(on_right, |this| this.border_l_1())
            .when(!on_right, |this| this.border_r_1())
            .border_color(theme.border)
            .relative()
            .child(content)
            .children(self.render_welcome_lock("sidebar"));
        // Before the first toggle, the sidebar shows at its width, without a slide.
        if self.sidebar.toggles == 0 {
            return container.w(px(to)).into_any_element();
        }
        container
            .with_animation(
                ("sidebar-slide", self.sidebar.toggles),
                Animation::new(SIDEBAR_SLIDE).with_easing(ease_out_quint()),
                move |sidebar, delta| sidebar.w(px(from + (to - from) * delta)),
            )
            .into_any_element()
    }

    fn render_sidebar_header(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sidebar-header")
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .pb_2()
            .border_b_1()
            .border_color(theme.border)
            .on_mouse_down(MouseButton::Left, super::move_window)
            .child(
                div()
                    .h(px(super::TOOLBAR_HEIGHT))
                    .pl(px(super::TRAFFIC_LIGHTS_WIDTH))
                    .pr_2()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .opacity(self.locked_opacity())
                    // The footer has the buttons of the extensions and the downloads button. So the header does not
                    // show them.
                    .child(self.render_nav_buttons(theme, cx))
                    .child(div().flex_1())
                    .children(self.render_app_menu_button(theme, cx)),
            )
            .child(
                div()
                    .px_2()
                    .flex()
                    .opacity(self.locked_opacity())
                    .child(self.location_bar.clone()),
            )
    }

    fn render_sidebar_toggle(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let icon = if self.sidebar_on_right() {
            IconName::PanelRight
        } else {
            IconName::PanelLeft
        };
        let label = if self.sidebar.expanded {
            "Collapse Sidebar"
        } else {
            "Expand Sidebar"
        };
        toolbar_button("toggle-sidebar", icon, true, theme)
            .tooltip(tooltip(label))
            .on_click(
                cx.listener(|this, _, window, cx| this.toggle_sidebar(&ToggleSidebar, window, cx)),
            )
    }

    /// When the sidebar holds the toolbar, the footer has the buttons of the toolbar that don't fit in the header. There
    /// is no bookmarks bar then, so a button lists the bookmarks.
    fn render_sidebar_footer(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sidebar-footer")
            .opacity(self.locked_opacity())
            .flex_none()
            .h(px(FOOTER_HEIGHT))
            .pl(px(FOOTER_PADDING))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .overflow_hidden()
            .border_t_1()
            .border_color(theme.border)
            .child(self.render_sidebar_toggle(theme, cx))
            .child(self.render_tab_view_button(theme, cx))
            .when(self.toolbar_in_sidebar(), |this| {
                this.children(self.render_toolbar_buttons_in_footer(theme, cx))
            })
    }

    fn render_toolbar_buttons_in_footer(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut buttons = vec![
            toolbar_button("sidebar-bookmarks", IconName::Bookmark, true, theme)
                .tooltip(tooltip("Bookmarks"))
                .on_click(cx.listener(|this, _, window, cx| {
                    let pointer = window.mouse_position();
                    let top_of_footer = window.viewport_size().height - px(FOOTER_HEIGHT);
                    this.show_bookmarks_menu(
                        point(pointer.x - px(14.), top_of_footer + px(4.)),
                        Anchor::BottomLeft,
                        window,
                        cx,
                    )
                }))
                .into_any_element(),
            div().flex_1().into_any_element(),
            self.render_screenshot_button(theme, cx).into_any_element(),
        ];
        buttons.extend(self.render_extension_toolbar_buttons(theme, cx));
        // The open panel hangs from the button.
        if self.downloads.read(cx).has_unseen()
            || self.downloads.read(cx).has_finished_unseen()
            || self.downloads_panel.is_some()
        {
            buttons.push(self.render_downloads_button(theme, cx));
        }
        buttons
    }

    fn render_sidebar_edge(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let on_right = self.sidebar_on_right();
        let lit = self.sidebar_edge_lit();
        // The fade is a child of the edge. Its ID changes with each fade, and as the edge's own ID that would make GPUI
        // forget the mouse down that starts a drag.
        let highlight = (self.sidebar.edge_fades > 0).then(|| {
            div().absolute().inset_0().with_animation(
                ("sidebar-edge-fade", self.sidebar.edge_fades),
                Animation::new(SIDEBAR_EDGE_FADE).with_easing(ease_out_quint()),
                move |highlight, delta| {
                    let shown = if lit { delta } else { 1. - delta };
                    highlight.bg(theme.accent.opacity(SIDEBAR_EDGE_OPACITY * shown))
                },
            )
        });
        div()
            .id("sidebar-edge")
            .debug_selector(|| "sidebar-edge".into())
            .absolute()
            .top_0()
            .bottom_0()
            .when(on_right, |this| this.left_0())
            .when(!on_right, |this| this.right_0())
            .w(px(5.))
            .cursor_col_resize()
            .children(highlight)
            // GPUI reports no hover while the button is down. So the edge stays lit while it is pressed or dragged.
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.light_sidebar_edge(|edge| edge.sidebar.edge_hovered = *hovered, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.light_sidebar_edge(|edge| edge.sidebar.edge_pressed = true, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.light_sidebar_edge(|edge| edge.sidebar.edge_pressed = false, cx)
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.light_sidebar_edge(|edge| edge.sidebar.edge_pressed = false, cx)
                }),
            )
            .on_drag(DraggedSidebarEdge, |_, _, _, cx| {
                cx.new(|_| DraggedSidebarEdge)
            })
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.sidebar.width = DEFAULT_SIDEBAR_WIDTH;
                    this.save_ui_state(cx);
                    cx.notify();
                }
            }))
    }

    fn sidebar_edge_lit(&self) -> bool {
        self.sidebar.edge_hovered || self.sidebar.edge_pressed
    }

    fn light_sidebar_edge(&mut self, change: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
        let was_lit = self.sidebar_edge_lit();
        change(self);
        if self.sidebar_edge_lit() != was_lit {
            self.sidebar.edge_fades += 1;
            cx.notify();
        }
    }

    fn render_tab_list(&self, theme: Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut list = div()
            .id("tabs")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_0p5()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(theme.hover.opacity(0.5)))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.open_files_dropped_on_tab_bar(files, window, cx)
            }));

        let pinned: Vec<&Tab> = self.tabs.iter().filter(|tab| tab.pinned).collect();
        if !pinned.is_empty() {
            list = list.child(
                div()
                    .flex_none()
                    .pb_1()
                    .mb_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .grid()
                    .grid_cols(self.pinned_columns(pinned.len()))
                    .gap(px(PINNED_TILE_GAP))
                    .children(
                        pinned
                            .iter()
                            .map(|tab| self.render_pinned_tab(tab, None, theme, cx)),
                    ),
            );
        }

        let mut ungrouped: Vec<&Tab> = Vec::new();
        for segment in self.segments() {
            match segment {
                Segment::Tab(tab) => ungrouped.push(tab),
                Segment::Group(group, tabs) => {
                    list = list
                        .children(self.render_tab_rows(&std::mem::take(&mut ungrouped), theme, cx))
                        .child(self.render_group(group, &tabs, theme, cx));
                }
            }
        }
        list = list.children(self.render_tab_rows(&ungrouped, theme, cx));

        let ends_drag = move |style: gpui::StyleRefinement,
                              _: &DraggedTab,
                              _: &mut Window,
                              _: &mut gpui::App| { style.bg(theme.hover) };
        list.child(
            div()
                .id("sidebar-new-tab")
                .debug_selector(|| "sidebar-new-tab".into())
                .opacity(self.locked_opacity())
                .flex_none()
                .px_2()
                .h(px(TAB_HEIGHT))
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .text_color(theme.muted_text)
                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                .child(div().w(px(16.)).flex().justify_center().child("+"))
                .child("New Tab")
                .drag_over::<DraggedTab>(ends_drag)
                .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                    this.drop_tab_at_end(dragged.tab, cx)
                }))
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx)))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _, window, cx| this.new_tab_with_selected_text(window, cx)),
                ),
        )
        // A drop on the empty rest of the sidebar also takes the tab out of its group. A press there moves the window,
        // as on the toolbar.
        .child(
            div()
                .id("sidebar-end")
                .debug_selector(|| "sidebar-end".into())
                .flex_1()
                .min_h(px(TAB_HEIGHT))
                .rounded_md()
                .on_mouse_down(MouseButton::Left, super::move_window)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, window, cx| this.show_tab_list_menu(window, cx)),
                )
                .drag_over::<DraggedTab>(ends_drag)
                .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                    this.drop_tab_at_end(dragged.tab, cx)
                })),
        )
    }

    /// The two tabs of a split share a row, the left pane's first, while they are next to each other in the list.
    pub(super) fn render_tab_rows(
        &self,
        tabs: &[&Tab],
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let mut index = 0;
        while let Some(&tab) = tabs.get(index) {
            let pair = self.split_of(tab.id).map(|split| (split.left, split.right));
            match (pair, tabs.get(index + 1)) {
                (Some((left, right)), Some(&next)) if tab.id == left && next.id == right => {
                    rows.push(
                        div()
                            .debug_selector(|| "split-tabs".into())
                            .flex_none()
                            .flex()
                            .gap_0p5()
                            .p_0p5()
                            .rounded_lg()
                            .bg(theme.hover)
                            .child(self.render_tab(tab, TabRow::InSplit, theme, cx))
                            .child(self.render_tab(next, TabRow::InSplit, theme, cx))
                            .into_any_element(),
                    );
                    index += 2;
                }
                _ => {
                    rows.push(self.render_tab(tab, TabRow::Alone, theme, cx));
                    index += 1;
                }
            }
        }
        rows
    }
}
