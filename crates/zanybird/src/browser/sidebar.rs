//! The tab sidebar: the tabs and tab groups in a list, or, while collapsed, their icons in a narrow rail that expands
//! over the page while the pointer rests on it.

use std::{sync::Arc, time::Duration};

use gpui::{
    Anchor, Animation, AnimationExt as _, AnyElement, Context, DragMoveEvent, Empty, Entity,
    Focusable as _, MouseButton, MouseMoveEvent, RenderImage, SharedString, Window, anchored,
    deferred, div, ease_out_quint, img, point, prelude::*, px,
};
use gpui_component::input::{self, Input, InputEvent, InputState};
use gpui_kit_assets::IconName;

use super::{
    Browser, DEFAULT_SIDEBAR_WIDTH, GroupEditor, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, NewTab,
    Privacy, Tab, ToggleSidebar, toolbar_button,
};
use crate::{
    engine::TabId,
    tab_groups::{GroupColor, GroupId, TabGroup},
    theme::Theme,
};

/// The width of the collapsed sidebar, which shows the tabs' icons only.
pub const RAIL_WIDTH: f32 = 52.;
/// How long the pointer rests on the rail before the sidebar expands over the page.
const PEEK_DELAY: Duration = Duration::from_millis(150);
const TAB_HEIGHT: f32 = 32.;
/// The width of a pinned tab's tile in the list, so that the default width holds five a row.
const PINNED_TILE_WIDTH: f32 = 40.;
/// How long the sidebar takes to slide between the list and the rail.
const SIDEBAR_SLIDE: Duration = Duration::from_millis(220);
/// The height of the row of buttons at the bottom of the sidebar, when it holds the toolbar.
pub(super) const FOOTER_HEIGHT: f32 = 40.;

/// Where a tab dropped on another goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DropPlace {
    Before,
    /// Into a group with the other.
    Into,
    After,
}

/// The edge of the sidebar, being dragged to resize it.
pub struct DraggedSidebarEdge;

impl Render for DraggedSidebarEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// A tab being dragged in the sidebar.
pub struct DraggedTab {
    pub(super) tab: TabId,
    pub(super) title: SharedString,
    pub(super) favicon: Option<Arc<RenderImage>>,
    pub(super) theme: Theme,
    pub(super) width: f32,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .w(px(self.width - 24.))
            .h(px(TAB_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .bg(theme.selected)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .opacity(0.9)
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .child(tab_icon(self.favicon.clone(), false, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(self.title.clone()),
            )
    }
}

/// A run of the tab list: a tab of no group, or a group with its tabs, which are always next to each other.
pub(super) enum Segment<'a> {
    Tab(&'a Tab),
    Group(&'a TabGroup, Vec<&'a Tab>),
}

impl Browser {
    pub(super) fn group(&self, id: GroupId) -> Option<&TabGroup> {
        self.groups.iter().find(|group| group.id == id)
    }

    fn group_mut(&mut self, id: GroupId) -> Option<&mut TabGroup> {
        self.groups.iter_mut().find(|group| group.id == id)
    }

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

    /// Moves a tab to `index` of the list without it.
    pub(super) fn move_tab(&mut self, tab: TabId, index: impl FnOnce(&[Tab]) -> usize) {
        let Some(from) = self.tab_index(tab) else {
            return;
        };
        let moved = self.tabs.remove(from);
        let to = index(&self.tabs).min(self.tabs.len());
        self.tabs.insert(to, moved);
    }

    /// Forgets the groups that have no tabs left.
    pub(super) fn prune_groups(&mut self) {
        let tabs = &self.tabs;
        self.groups
            .retain(|group| tabs.iter().any(|tab| tab.group == Some(group.id)));
        if let Some(editor) = &self.group_editor
            && self.group(editor.group).is_none()
        {
            self.group_editor = None;
        }
    }

    /// A pinned tab dragged in among the others is pinned no longer.
    pub(super) fn unpin_dragged_tab(&mut self, dragged: TabId, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(dragged)
            && std::mem::take(&mut tab.pinned)
        {
            cx.notify();
        }
    }

    /// Dropping a tab on a pinned one pins it, after that one.
    pub(super) fn drop_tab_on_pinned_tab(
        &mut self,
        dragged: TabId,
        target: TabId,
        cx: &mut Context<Self>,
    ) {
        if dragged == target {
            return;
        }
        if let Some(tab) = self.tab_mut(dragged) {
            tab.pinned = true;
            tab.group = None;
        }
        self.move_tab(dragged, |tabs| {
            tabs.iter()
                .position(|tab| tab.id == target)
                .map_or(0, |index| index + 1)
        });
        self.prune_groups();
        cx.notify();
    }

    /// Dropping a tab on another puts the two in a group: the target's, or a new one.
    fn drop_tab_on_tab(
        &mut self,
        dragged: TabId,
        target: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dragged == target {
            return;
        }
        self.unpin_dragged_tab(dragged, cx);
        let Some(target_group) = self
            .tabs
            .iter()
            .find(|tab| tab.id == target)
            .map(|tab| tab.group)
        else {
            return;
        };
        let (group, created) = match target_group {
            Some(group) => (group, false),
            None => {
                let group = self.create_group();
                if let Some(tab) = self.tab_mut(target) {
                    tab.group = Some(group);
                }
                (group, true)
            }
        };
        if let Some(tab) = self.tab_mut(dragged) {
            tab.group = Some(group);
        }
        self.move_tab(dragged, |tabs| {
            tabs.iter()
                .position(|tab| tab.id == target)
                .map_or(tabs.len(), |index| index + 1)
        });
        self.prune_groups();
        if created {
            self.edit_group(group, window, cx);
        }
        cx.notify();
    }

    /// Dropping a tab on a group's header puts it at the end of the group.
    pub(super) fn drop_tab_on_group(
        &mut self,
        dragged: TabId,
        group: GroupId,
        cx: &mut Context<Self>,
    ) {
        self.unpin_dragged_tab(dragged, cx);
        if let Some(tab) = self.tab_mut(dragged) {
            tab.group = Some(group);
        }
        self.move_tab(dragged, |tabs| {
            tabs.iter()
                .rposition(|tab| tab.group == Some(group))
                .map_or(tabs.len(), |index| index + 1)
        });
        self.prune_groups();
        cx.notify();
    }

    /// Dropping a tab below the list takes it out of its group, to the end of the list.
    pub(super) fn drop_tab_at_end(&mut self, dragged: TabId, cx: &mut Context<Self>) {
        self.unpin_dragged_tab(dragged, cx);
        if let Some(tab) = self.tab_mut(dragged) {
            tab.group = None;
        }
        self.move_tab(dragged, |tabs| tabs.len());
        self.prune_groups();
        cx.notify();
    }

    pub(super) fn create_group(&mut self) -> GroupId {
        let id = GroupId(self.next_group_id);
        self.next_group_id += 1;
        // Each new group takes the next color, so that groups next to each other look apart. Grey is left for the user
        // to choose.
        let colors = &GroupColor::ALL[1..];
        let color = colors[self.groups.len() % colors.len()];
        self.groups.push(TabGroup {
            id,
            name: SharedString::default(),
            color,
            collapsed: false,
        });
        id
    }

    pub(super) fn toggle_group_collapsed(&mut self, id: GroupId, cx: &mut Context<Self>) {
        if let Some(group) = self.group_mut(id) {
            group.collapsed = !group.collapsed;
            cx.notify();
        }
    }

    pub(super) fn edit_group(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.group(id) else {
            return;
        };
        let name = group.name.to_string();
        let name_field = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("Name this group");
            field.set_value(name, window, cx);
            field
        });
        let subscription = cx.subscribe_in(
            &name_field,
            window,
            move |this, field: &Entity<InputState>, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let name = field.read(cx).value().trim().to_owned();
                    if let Some(group) = this.group_mut(id) {
                        group.name = name.into();
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => this.close_group_editor(window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        window.focus(&name_field.focus_handle(cx), cx);
        name_field.update(cx, |field, cx| field.select_all(window, cx));
        // The editor opens where the pointer is: on the group's menu button, or where a tab was dropped to make it.
        let position = window.mouse_position() + point(px(-12.), px(14.));
        self.group_editor = Some(GroupEditor {
            group: id,
            position,
            name_field,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn close_group_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.group_editor.take() else {
            return;
        };
        if editor.name_field.focus_handle(cx).is_focused(window) {
            window.focus(&self.page_focus, cx);
        }
        cx.notify();
    }

    fn set_group_color(&mut self, id: GroupId, color: GroupColor, cx: &mut Context<Self>) {
        if let Some(group) = self.group_mut(id) {
            group.color = color;
            cx.notify();
        }
    }

    fn ungroup(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        for tab in &mut self.tabs {
            if tab.group == Some(id) {
                tab.group = None;
            }
        }
        self.close_group_editor(window, cx);
        self.prune_groups();
        cx.notify();
    }

    fn close_group(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        self.close_group_editor(window, cx);
        let tabs: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.group == Some(id))
            .map(|tab| tab.id)
            .collect();
        for tab in tabs {
            self.close_tab(tab, window, cx);
        }
        self.prune_groups();
    }

    fn new_tab_in_group(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        self.close_group_editor(window, cx);
        self.open_tab("", window, cx);
        if let Some(tab) = self.active_tab {
            self.drop_tab_on_group(tab, id, cx);
            if let Some(group) = self.group_mut(id) {
                group.collapsed = false;
            }
        }
    }

    pub(super) fn rail_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if !self.tab_settings.vertical_tabs_expand_on_hover {
            return;
        }
        if !hovered {
            if !self.sidebar_peek {
                self.peek_task = None;
            }
            return;
        }
        self.peek_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PEEK_DELAY).await;
            this.update(cx, |this, cx| {
                this.sidebar_peek = true;
                this.peek_count += 1;
                cx.notify();
            })
            .ok();
        }));
    }

    fn end_peek(&mut self, cx: &mut Context<Self>) {
        // The group editor floats beside the sidebar, which stays while it is open.
        if !self.sidebar_peek || self.group_editor.is_some() {
            return;
        }
        self.sidebar_peek = false;
        self.peek_task = None;
        cx.notify();
    }

    /// Follows the edge of the sidebar as the user drags it. The row under the toolbar starts at the window's left edge.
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
        if width != self.sidebar_width {
            self.sidebar_width = width;
            self.save_ui_state(cx);
            cx.notify();
        }
    }

    /// The sidebar in the row under the toolbar: the full list, or the rail. Switching between them slides its edge from
    /// one width to the other.
    pub(super) fn render_sidebar(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let on_right = self.sidebar_on_right();
        let (content, from, to) = if self.sidebar_expanded {
            let list = div()
                .relative()
                .w(px(self.sidebar_width))
                .h_full()
                .flex()
                .flex_col()
                .when(self.toolbar_in_sidebar(), |this| {
                    this.child(self.render_sidebar_header(theme, cx))
                })
                .child(self.render_tab_list(theme, cx))
                .when(self.toolbar_in_sidebar(), |this| {
                    this.child(self.render_sidebar_footer(theme, cx))
                })
                .child(self.render_sidebar_edge(theme, cx))
                .into_any_element();
            (list, RAIL_WIDTH, self.sidebar_width)
        } else {
            (self.render_rail(theme, cx), self.sidebar_width, RAIL_WIDTH)
        };
        let container = div()
            .id("sidebar")
            .flex_none()
            .h_full()
            .overflow_hidden()
            .bg(theme.sidebar)
            .when(on_right, |this| this.border_l_1())
            .when(!on_right, |this| this.border_r_1())
            .border_color(theme.border)
            .child(content);
        // The first frame shows the sidebar as it is, without sliding.
        if self.sidebar_toggles == 0 {
            return container.w(px(to)).into_any_element();
        }
        container
            .with_animation(
                ("sidebar-slide", self.sidebar_toggles),
                Animation::new(SIDEBAR_SLIDE).with_easing(ease_out_quint()),
                move |sidebar, delta| sidebar.w(px(from + (to - from) * delta)),
            )
            .into_any_element()
    }

    /// The top of the open sidebar, when it holds the toolbar: the window's title bar, with the buttons that navigate, and
    /// the location bar under them.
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
                    // The footer has the button that collapses the sidebar, and the extensions' and downloads'.
                    .child(self.render_nav_buttons(theme, false, cx))
                    .child(div().flex_1())
                    .children(self.render_app_menu_button(theme, cx)),
            )
            .child(div().px_2().flex().child(self.location_bar.clone()))
    }

    /// The bottom of the open sidebar, when it holds the toolbar: the buttons that collapse it and list the bookmarks,
    /// which have no bar, and the extensions' buttons, with the downloads' while there is a download the user has not
    /// looked at.
    fn render_sidebar_footer(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let tooltip = |text: &'static str| {
            move |window: &mut Window, cx: &mut gpui::App| {
                gpui_component::tooltip::Tooltip::new(text).build(window, cx)
            }
        };
        div()
            .id("sidebar-footer")
            .flex_none()
            .h(px(FOOTER_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .overflow_hidden()
            .border_t_1()
            .border_color(theme.border)
            .child(
                toolbar_button("sidebar-collapse", IconName::PanelLeftClose, true, theme)
                    .tooltip(tooltip("Collapse Sidebar"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_sidebar(&ToggleSidebar, window, cx)
                    })),
            )
            .child(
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
                    })),
            )
            .child(div().flex_1())
            .child(self.render_screenshot_button(theme, cx))
            // NB: Extensions do not run in private windows.
            .when(self.privacy == Privacy::Normal, |this| {
                this.children(self.render_extension_toolbar_buttons(theme, cx))
            })
            .when(self.downloads.read(cx).has_unseen(), |this| {
                this.child(self.render_downloads_button(theme, cx))
            })
    }

    /// The strip along the sidebar's inner edge that resizes it, or sets it back to its first width on a double click.
    fn render_sidebar_edge(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let on_right = self.sidebar_on_right();
        div()
            .id("sidebar-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .when(on_right, |this| this.left_0())
            .when(!on_right, |this| this.right_0())
            .w(px(5.))
            .cursor_col_resize()
            .hover(|this| this.bg(theme.accent.opacity(0.35)))
            .on_drag(DraggedSidebarEdge, |_, _, _, cx| {
                cx.new(|_| DraggedSidebarEdge)
            })
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.sidebar_width = DEFAULT_SIDEBAR_WIDTH;
                    this.save_ui_state(cx);
                    cx.notify();
                }
            }))
    }

    /// The full list floating over the page, while the pointer rests on the rail. Covering the page lets GPUI see the
    /// pointer leave, which it does not over the page's native view.
    pub(super) fn render_sidebar_peek(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.sidebar_expanded || !self.sidebar_peek {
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
                .absolute()
                .top_0()
                .when(on_right, |this| this.right_0().border_l_1())
                .when(!on_right, |this| this.left_0().border_r_1())
                .bottom_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .bg(theme.sidebar)
                .border_color(theme.border)
                .shadow_xl()
                .occlude()
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !*hovered {
                        this.end_peek(cx);
                    }
                }))
                .child(
                    self.render_tab_list(theme, cx)
                        .w(px(self.sidebar_width))
                        .flex_none(),
                )
                // The list slides out from the rail.
                .with_animation(
                    ("sidebar-peek", self.peek_count),
                    Animation::new(SIDEBAR_SLIDE).with_easing(ease_out_quint()),
                    {
                        let width = self.sidebar_width;
                        move |peek, delta| peek.w(px(RAIL_WIDTH + (width - RAIL_WIDTH) * delta))
                    },
                )
                .into_any_element(),
        ]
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
            .gap_0p5();

        let pinned: Vec<&Tab> = self.tabs.iter().filter(|tab| tab.pinned).collect();
        if !pinned.is_empty() {
            list = list.child(
                div()
                    .flex_none()
                    .pb_1()
                    .mb_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(
                        pinned
                            .iter()
                            .map(|tab| self.render_pinned_tab(tab, PINNED_TILE_WIDTH, theme, cx)),
                    ),
            );
        }

        for segment in self.segments() {
            match segment {
                Segment::Tab(tab) => list = list.child(self.render_tab(tab, theme, cx)),
                Segment::Group(group, tabs) => {
                    list = list.child(self.render_group(group, &tabs, theme, cx));
                }
            }
        }

        let ends_drag = move |style: gpui::StyleRefinement,
                              _: &DraggedTab,
                              _: &mut Window,
                              _: &mut gpui::App| { style.bg(theme.hover) };
        list.child(
            div()
                .id("sidebar-new-tab")
                .flex_none()
                .px_2()
                .h(px(TAB_HEIGHT))
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .text_color(theme.muted_text)
                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                .cursor_pointer()
                .child(div().w(px(16.)).flex().justify_center().child("+"))
                .child("New Tab")
                .drag_over::<DraggedTab>(ends_drag)
                .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                    this.drop_tab_at_end(dragged.tab, cx)
                }))
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx))),
        )
        // The rest of the sidebar takes a tab out of its group too, and moves the window, as the toolbar does.
        .child(
            div()
                .id("sidebar-end")
                .debug_selector(|| "sidebar-end".into())
                .flex_1()
                .min_h(px(TAB_HEIGHT))
                .rounded_md()
                .on_mouse_down(MouseButton::Left, super::move_window)
                .drag_over::<DraggedTab>(ends_drag)
                .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                    this.drop_tab_at_end(dragged.tab, cx)
                })),
        )
    }

    fn render_group(
        &self,
        group: &TabGroup,
        tabs: &[&Tab],
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = group.id;
        let color = group.color.hsla();
        let is_editing = self
            .group_editor
            .as_ref()
            .is_some_and(|editor| editor.group == id);
        // A collapsed group still shows its tab that is active.
        let shown_tabs: Vec<&Tab> = tabs
            .iter()
            .copied()
            .filter(|tab| !group.collapsed || self.active_tab == Some(tab.id))
            .collect();

        let header = div()
            .id(("group", id.0))
            .group("group-header")
            .relative()
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover))
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(color.opacity(0.25)))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab_on_group(dragged.tab, id, cx)
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_group_collapsed(id, cx)))
            .child(
                div()
                    .w(px(16.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .text_color(theme.muted_text)
                    .text_size(px(10.))
                    .child(if group.collapsed { "▶" } else { "▼" }),
            )
            .child(
                div()
                    .min_w_0()
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .bg(color)
                    .text_color(gpui::white())
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(group.display_name()),
            )
            .when(group.collapsed, |this| {
                this.child(
                    div()
                        .flex_none()
                        .text_color(theme.muted_text)
                        .text_size(px(12.))
                        .child(format!("{}", tabs.len())),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .id(("edit-group", id.0))
                    .flex_none()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .text_color(theme.muted_text)
                    .invisible()
                    .group_hover("group-header", |this| this.visible())
                    .when(is_editing, |this| this.visible())
                    .hover(|this| this.bg(theme.selected).text_color(theme.text))
                    .child("⋯")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if this
                            .group_editor
                            .as_ref()
                            .is_some_and(|editor| editor.group == id)
                        {
                            this.close_group_editor(window, cx);
                        } else {
                            this.edit_group(id, window, cx);
                        }
                    })),
            )
            .when(is_editing, |this| {
                this.child(self.render_group_editor(group, theme, cx))
            });

        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(header)
            .when(!shown_tabs.is_empty(), |this| {
                this.child(
                    div()
                        .ml(px(15.))
                        .pl(px(6.))
                        .border_l_2()
                        .border_color(color)
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .children(shown_tabs.iter().map(|tab| self.render_tab(tab, theme, cx))),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_group_editor(
        &self,
        group: &TabGroup,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = group.id;
        let Some(editor) = &self.group_editor else {
            return div().into_any_element();
        };

        let menu_item = |label: &'static str, item_id: &'static str| {
            div()
                .id(item_id)
                .px_2()
                .h(px(26.))
                .flex()
                .items_center()
                .rounded_md()
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover))
                .child(label)
        };

        deferred(
            anchored()
                .position(editor.position)
                .snap_to_window_with_margin(px(8.))
                .child(
                    div()
                        .id("group-editor")
                        .occlude()
                        .w(px(232.))
                        .p_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .rounded_lg()
                        .bg(theme.chrome)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xl()
                        .text_color(theme.text)
                        .on_mouse_down_out(
                            cx.listener(|this, _, window, cx| this.close_group_editor(window, cx)),
                        )
                        // Clicks in the editor are not clicks on the group's header.
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                            this.close_group_editor(window, cx)
                        }))
                        .child(Input::new(&editor.name_field).h(px(28.)))
                        .child(div().flex().justify_between().px_0p5().children(
                            GroupColor::ALL.into_iter().map(|color| {
                                let is_selected = color == group.color;
                                div()
                                    .id(color.name())
                                    .size(px(20.))
                                    .flex_none()
                                    .rounded_full()
                                    .bg(color.hsla())
                                    .cursor_pointer()
                                    .border_2()
                                    .border_color(if is_selected {
                                        theme.text
                                    } else {
                                        color.hsla()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_group_color(id, color, cx)
                                    }))
                            }),
                        ))
                        .child(div().h(px(1.)).bg(theme.border))
                        .child(menu_item("New Tab in Group", "group-new-tab").on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.new_tab_in_group(id, window, cx)
                            }),
                        ))
                        .child(menu_item("Ungroup", "group-ungroup").on_click(
                            cx.listener(move |this, _, window, cx| this.ungroup(id, window, cx)),
                        ))
                        .child(
                            menu_item("Close Group", "group-close").on_click(cx.listener(
                                move |this, _, window, cx| this.close_group(id, window, cx),
                            )),
                        ),
                ),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn render_tab(&self, tab: &Tab, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = tab.id;
        let is_active = self.active_tab == Some(id);
        let title = if tab.title.is_empty() {
            tab.url.clone()
        } else {
            tab.title.clone()
        };
        let dragged = DraggedTab {
            tab: id,
            title: title.clone(),
            favicon: tab.favicon.clone(),
            theme,
            width: self.sidebar_width,
        };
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
            .flex_none()
            .h(px(TAB_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .when(is_active, |this| this.bg(theme.selected).shadow_sm())
            .when(!is_active, |this| this.hover(|this| this.bg(theme.hover)))
            .on_drag(dragged, |dragged, _, _, cx| {
                cx.new(|_| DraggedTab {
                    tab: dragged.tab,
                    title: dragged.title.clone(),
                    favicon: dragged.favicon.clone(),
                    theme: dragged.theme,
                    width: dragged.width,
                })
            })
            // The top and bottom of a tab put the dragged tab before or after it; the middle groups the two.
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                    let position = event.event.position;
                    let bounds = event.bounds;
                    let place =
                        (bounds.contains(&position) && event.drag(cx).tab != id).then(|| {
                            let fraction = (position.y - bounds.top()) / bounds.size.height;
                            if fraction < 0.3 {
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
                match this.tab_drop_hint.take().filter(|(tab, _)| *tab == id) {
                    Some((_, DropPlace::Before)) => {
                        this.drop_tab_beside(dragged.tab, id, false, cx)
                    }
                    Some((_, DropPlace::After)) => this.drop_tab_beside(dragged.tab, id, true, cx),
                    _ => this.drop_tab_on_tab(dragged.tab, id, window, cx),
                }
            }))
            .child(tab_icon(tab.favicon.clone(), tab.is_loading, theme))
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
            // The two tabs of a split are marked as such.
            .when(self.is_split(id), |this| {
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
                this.focus_page(window, cx);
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

    /// A pinned tab: its icon on a tile, which a tab dropped on pins after it.
    pub(super) fn render_pinned_tab(
        &self,
        tab: &Tab,
        width: f32,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let is_active = self.active_tab == Some(id);
        let title = if tab.title.is_empty() {
            tab.url.clone()
        } else {
            tab.title.clone()
        };
        let dragged = DraggedTab {
            tab: id,
            title,
            favicon: tab.favicon.clone(),
            theme,
            width: self.sidebar_width,
        };
        div()
            .id(("pinned-tab", id))
            .debug_selector(move || format!("pinned-tab-{id}"))
            .flex_none()
            .w(px(width))
            .h(px(TAB_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .bg(theme.hover.opacity(0.5))
            .when(is_active, |this| this.bg(theme.selected).shadow_sm())
            .when(!is_active, |this| this.hover(|this| this.bg(theme.hover)))
            .child(self.render_badged_tab_icon(tab, theme, cx))
            .on_drag(dragged, |dragged, _, _, cx| {
                cx.new(|_| DraggedTab {
                    tab: dragged.tab,
                    title: dragged.title.clone(),
                    favicon: dragged.favicon.clone(),
                    theme: dragged.theme,
                    width: dragged.width,
                })
            })
            .drag_over::<DraggedTab>(move |style, _, _, _| {
                style.border_1().border_color(theme.accent)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab_on_pinned_tab(dragged.tab, id, cx)
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_tab(id, window, cx);
                this.focus_page(window, cx);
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

    /// The collapsed sidebar: each tab's icon, with each group marked in its color.
    fn render_rail(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut rail = div()
            .id("sidebar-rail")
            .w(px(RAIL_WIDTH))
            .flex_none()
            .h_full()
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
                        .map(|tab| self.render_pinned_tab(tab, 32., theme, cx)),
                )
                .child(div().w(px(24.)).h(px(1.)).my_1().bg(theme.border));
        }

        for segment in self.segments() {
            match segment {
                Segment::Tab(tab) => rail = rail.child(self.render_rail_tab(tab, None, theme, cx)),
                Segment::Group(group, tabs) => {
                    let color = group.color.hsla();
                    let mut column = div()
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

        rail.child(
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
                .cursor_pointer()
                .child("+")
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx))),
        )
        // The rest of the rail moves the window, as the toolbar does.
        .child(
            div()
                .id("rail-end")
                .flex_1()
                .w_full()
                .on_mouse_down(MouseButton::Left, super::move_window),
        )
        .into_any_element()
    }

    fn render_rail_tab(
        &self,
        tab: &Tab,
        group: Option<&TabGroup>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let is_active = self.active_tab == Some(id);
        div()
            .id(("rail-tab", id))
            .debug_selector(move || format!("rail-tab-{id}"))
            .flex_none()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .when(is_active, |this| {
                this.bg(theme.selected)
                    .shadow_sm()
                    .when_some(group, |this, group| {
                        this.border_1().border_color(group.color.hsla())
                    })
            })
            .when(!is_active, |this| this.hover(|this| this.bg(theme.hover)))
            .child(self.render_badged_tab_icon(tab, theme, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_tab(id, window, cx);
                this.focus_page(window, cx);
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

    /// The icon of a tab that shows only its icon, with a mark for what its page does.
    pub(super) fn render_badged_tab_icon(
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
            .child(tab_icon(tab.favicon.clone(), tab.is_loading, theme))
            .children(self.render_tab_icon_badge(tab, theme, cx))
            .into_any_element()
    }
}

pub(super) fn tab_icon(
    favicon: Option<Arc<RenderImage>>,
    is_loading: bool,
    theme: Theme,
) -> AnyElement {
    let icon: AnyElement = match favicon {
        Some(favicon) => img(favicon).size(px(16.)).into_any_element(),
        None => div()
            .size(px(8.))
            .rounded_full()
            .bg(if is_loading {
                theme.accent
            } else {
                theme.muted_text
            })
            .into_any_element(),
    };
    div()
        .w(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(icon)
        .into_any_element()
}
