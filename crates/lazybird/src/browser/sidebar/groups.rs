use gpui::{
    AnyElement, Entity, Focusable as _, SharedString, Window, anchored, deferred, div, point,
    prelude::*, px,
};
use gpui_component::input::{self, Input, InputEvent, InputState};

use crate::browser::{Browser, GroupEditor, Tab, sidebar::DraggedTab};
use crate::{
    engine::TabId,
    tab_groups::{GroupColor, GroupId, TabGroup},
    theme::Theme,
};

impl Browser {
    pub(in crate::browser) fn group(&self, id: GroupId) -> Option<&TabGroup> {
        self.groups.iter().find(|group| group.id == id)
    }

    pub(in crate::browser) fn group_mut(&mut self, id: GroupId) -> Option<&mut TabGroup> {
        self.groups.iter_mut().find(|group| group.id == id)
    }

    pub(in crate::browser) fn prune_groups(&mut self) {
        let tabs = &self.tabs;
        self.groups
            .retain(|group| tabs.iter().any(|tab| tab.group == Some(group.id)));
        if let Some(editor) = &self.group_editor
            && self.group(editor.group).is_none()
        {
            self.group_editor = None;
        }
    }

    pub(in crate::browser) fn create_group(&mut self) -> GroupId {
        let id = GroupId(self.next_group_id);
        self.next_group_id += 1;
        // Each new group takes the next color, so that groups next to each other look different. The slice leaves out
        // grey, so that only the user picks grey.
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

    pub(in crate::browser) fn toggle_group_collapsed(
        &mut self,
        id: GroupId,
        cx: &mut Context<Self>,
    ) {
        if let Some(group) = self.group_mut(id) {
            group.collapsed = !group.collapsed;
            cx.notify();
        }
    }

    pub(in crate::browser) fn edit_group(
        &mut self,
        id: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        // The editor opens at the pointer. The pointer is on the menu button of the group, or where the user dropped a
        // tab to make the group.
        let position = window.mouse_position() + point(px(-12.), px(14.));
        self.group_editor = Some(GroupEditor {
            group: id,
            position,
            name_field,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(in crate::browser) fn close_group_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.group_editor.take() else {
            return;
        };
        if editor.name_field.focus_handle(cx).is_focused(window) {
            window.focus(&self.page_focus, cx);
        }
        cx.notify();
    }

    pub(in crate::browser) fn set_group_color(
        &mut self,
        id: GroupId,
        color: GroupColor,
        cx: &mut Context<Self>,
    ) {
        if let Some(group) = self.group_mut(id) {
            group.color = color;
            cx.notify();
        }
    }

    pub(in crate::browser) fn ungroup(
        &mut self,
        id: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for tab in &mut self.tabs {
            if tab.group == Some(id) {
                tab.group = None;
            }
        }
        self.close_group_editor(window, cx);
        self.prune_groups();
        cx.notify();
    }

    pub(in crate::browser) fn close_group(
        &mut self,
        id: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::browser) fn new_tab_in_group(
        &mut self,
        id: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_group_editor(window, cx);
        if let Some(group) = self.group_mut(id) {
            group.collapsed = false;
        }
        self.open_tab_with(
            "",
            crate::browser::OpenTab {
                group: Some(id),
                ..Default::default()
            },
            window,
            cx,
        );
    }

    pub(in crate::browser) fn render_group(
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
        // A collapsed group still shows its active tab.
        let shown_tabs: Vec<&Tab> = tabs
            .iter()
            .copied()
            .filter(|tab| !group.collapsed || self.active_tab == Some(tab.id))
            .collect();

        let header = div()
            .id(("group", id.0))
            .debug_selector(move || format!("group-{}", id.0))
            .group("group-header")
            .relative()
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .hover(|this| this.bg(theme.hover))
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(color.opacity(0.25)))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab_on_group(dragged.tab, id, cx)
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_group_collapsed(id, cx)))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.edit_group(id, window, cx)
                }),
            )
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
                        .children(self.render_tab_rows(&shown_tabs, theme, cx)),
                )
            })
            .into_any_element()
    }

    pub(in crate::browser) fn render_group_editor(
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
                        .debug_selector(|| "group-editor".into())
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
                        // A click in the editor must not count as a click on the header of the group.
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
}
