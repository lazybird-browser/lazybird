//! An extension's sidebar (`sidePanel` in Chrome, `sidebar_action` in Firefox) shows beside the pages, on the side away
//! from the vertical tabs. The engine owns the sidebars and decides which one a window shows: a sidebar of a tab hides
//! while another tab shows. As for the split, a native view shows the sidebar's remote layer on macOS, and elsewhere the
//! sidebar shows copies of its frames.

use std::{cell::RefCell, num::NonZeroU32, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, DragMoveEvent, Empty, FocusHandle, Hsla, KeyDownEvent, KeyUpEvent, MouseButton,
    RenderImage, SharedString, Window, div, img, prelude::*, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::browser::{Browser, page_popups::Entry, prompts::dialogs::PageDialog, tabs::on_browser};
use crate::{
    engine::{ExtensionSidebarChoice, KeyEventKind, PageCursor, TabId},
    page::{
        PageContents, PageFrame, PageSizing, PageState, modifier_bits, page, page_size_tracker,
    },
    page_view::PageView,
    theme::Theme,
};

pub(in crate::browser) const DEFAULT_WIDTH: f32 = 320.;
pub(in crate::browser) const MIN_WIDTH: f32 = 200.;
const HEADER_HEIGHT: f32 = 32.;
const HANDLE_WIDTH: f32 = 4.;

pub(in crate::browser) struct ExtensionSidebar {
    pub(in crate::browser) tab: TabId,
    pub(in crate::browser) extension_id: SharedString,
    pub(in crate::browser) name: SharedString,
    pub(in crate::browser) visible: bool,
    pub(in crate::browser) frame: Option<(Arc<RenderImage>, f32)>,
    cursor: PageCursor,
    pub(in crate::browser) background: Option<Hsla>,
    pub(in crate::browser) dialog: Option<PageDialog>,
}

#[derive(Default)]
pub(in crate::browser) struct ExtensionSidebars {
    /// The latest is last. Each window shows one sidebar at a time. The others belong to tabs that don't show.
    pub(in crate::browser) sidebars: Vec<ExtensionSidebar>,
    /// The extensions whose sidebar the user can show, for the active tab.
    pub(in crate::browser) choices: Vec<ExtensionSidebarChoice>,
    /// The sidebar has a native view where the main pane has one.
    view: Option<PageView>,
    layer: Option<NonZeroU32>,
    /// Made with the first sidebar. Where there is a native view, this is the view's focus.
    focus: Option<FocusHandle>,
    pub(in crate::browser) state: Rc<RefCell<PageState>>,
    /// In points. Every window shares the width the user gave a sidebar last.
    pub(in crate::browser) width: Option<f32>,
}

pub struct DraggedSidebarHandle;

impl Render for DraggedSidebarHandle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Browser {
    /// The sidebar that the window shows.
    pub(in crate::browser) fn shown_extension_sidebar(&self) -> Option<&ExtensionSidebar> {
        self.extension_sidebars
            .sidebars
            .iter()
            .rev()
            .find(|sidebar| sidebar.visible)
    }

    pub(in crate::browser) fn shown_extension_sidebar_tab(&self) -> Option<TabId> {
        self.shown_extension_sidebar().map(|sidebar| sidebar.tab)
    }

    /// Every sidebar of the window, also those that don't show, because their events come as the events of a tab.
    pub(in crate::browser) fn has_extension_sidebar(&self, tab: TabId) -> bool {
        self.extension_sidebars
            .sidebars
            .iter()
            .any(|sidebar| sidebar.tab == tab)
    }

    pub(in crate::browser) fn extension_sidebar_mut(
        &mut self,
        tab: TabId,
    ) -> Option<&mut ExtensionSidebar> {
        self.extension_sidebars
            .sidebars
            .iter_mut()
            .find(|sidebar| sidebar.tab == tab)
    }

    pub(in crate::browser) fn automation_extension_sidebar(&self) -> serde_json::Value {
        let Some(sidebar) = self.shown_extension_sidebar() else {
            return serde_json::Value::Null;
        };
        let state = self.extension_sidebars.state.borrow();
        serde_json::json!({
            "tab": sidebar.tab,
            "extension": sidebar.extension_id.as_ref(),
            "name": sidebar.name.as_ref(),
            "size": state.last_size().map(|(size, scale_factor)| {
                [size.width as f32 / scale_factor, size.height as f32 / scale_factor]
            }),
        })
    }

    pub(in crate::browser) fn extension_sidebar_focus(&self) -> Option<FocusHandle> {
        self.extension_sidebars.focus.clone()
    }

    /// The sidebar's native view, the state of its page, and the sidebar that shows, once a sidebar opened.
    #[allow(clippy::type_complexity)]
    pub(in crate::browser) fn extension_sidebar_pane(
        &self,
    ) -> Option<(Option<&PageView>, &Rc<RefCell<PageState>>, Option<TabId>)> {
        self.extension_sidebars.focus.as_ref()?;
        Some((
            self.extension_sidebars.view.as_ref(),
            &self.extension_sidebars.state,
            self.shown_extension_sidebar_tab(),
        ))
    }

    pub(in crate::browser) fn extension_sidebar_opened(
        &mut self,
        tab: TabId,
        extension_id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if self.extension_sidebars.focus.is_none() {
            let view = match self
                .page_view
                .is_some()
                .then(|| PageView::new(engine.clone(), window, cx))
            {
                None => None,
                Some(Ok(view)) => Some(view),
                Some(Err(error)) => {
                    log::error!("Unable to make the view of an extension's sidebar: {error:#}");
                    engine.close_extension_sidebar(tab);
                    return;
                }
            };
            let focus = match &view {
                Some(view) => view.focus_handle(cx),
                None => cx.focus_handle(),
            };
            if let Some(view) = &view {
                view.set_remote_layer(self.extension_sidebars.layer);
            }
            self.extension_sidebars.view = view;
            self.extension_sidebars.focus = Some(focus);
        }
        if self.extension_sidebars.width.is_none() {
            self.extension_sidebars.width = self.ui_state.borrow().extension_sidebar_width;
        }
        self.extension_sidebars.sidebars.push(ExtensionSidebar {
            tab,
            extension_id: extension_id.into(),
            name: name.into(),
            visible: true,
            frame: None,
            cursor: PageCursor::default(),
            background: None,
            dialog: None,
        });
        self.shown_extension_sidebar_changed(window, cx);
        engine.extension_sidebar_placed(tab);
    }

    pub(in crate::browser) fn extension_sidebar_visibility_changed(
        &mut self,
        tab: TabId,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sidebar) = self.extension_sidebar_mut(tab) else {
            return;
        };
        sidebar.visible = visible;
        // The engine sends the frame again when the sidebar shows again.
        let frame = if visible { None } else { sidebar.frame.take() };
        if let Some((image, _)) = frame {
            cx.drop_image(image, Some(window));
        }
        self.shown_extension_sidebar_changed(window, cx);
    }

    pub(in crate::browser) fn extension_sidebar_closed(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .extension_sidebars
            .sidebars
            .iter()
            .position(|sidebar| sidebar.tab == tab)
        else {
            return;
        };
        let sidebar = self.extension_sidebars.sidebars.remove(index);
        if let Some((image, _)) = sidebar.frame {
            cx.drop_image(image, Some(window));
        }
        if self.page_popup_tab() == Some(tab) {
            self.close_page_popup(cx);
        }
        self.shown_extension_sidebar_changed(window, cx);
    }

    pub(in crate::browser) fn extension_sidebar_layer_changed(
        &mut self,
        layer: Option<NonZeroU32>,
    ) {
        self.extension_sidebars.layer = layer;
        if let Some(view) = &self.extension_sidebars.view {
            view.set_remote_layer(layer);
        }
    }

    pub(in crate::browser) fn extension_sidebar_cursor_changed(
        &mut self,
        tab: TabId,
        cursor: &PageCursor,
    ) {
        if self.shown_extension_sidebar_tab() == Some(tab)
            && let Some(view) = &self.extension_sidebars.view
        {
            view.set_cursor(cursor);
        }
        if let Some(sidebar) = self.extension_sidebar_mut(tab) {
            sidebar.cursor = cursor.clone();
        }
    }

    pub(in crate::browser) fn extension_sidebars_changed(
        &mut self,
        choices: Vec<ExtensionSidebarChoice>,
        cx: &mut Context<Self>,
    ) {
        self.extension_sidebars.choices = choices;
        cx.notify();
    }

    /// The native view sends its input to the sidebar that shows. The keyboard leaves a sidebar that stops showing.
    fn shown_extension_sidebar_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self
            .shown_extension_sidebar()
            .map(|sidebar| (sidebar.tab, sidebar.cursor.clone()));
        if let Some(view) = &self.extension_sidebars.view {
            view.set_tab(shown.as_ref().map(|(tab, _)| *tab));
            if let Some((_, cursor)) = &shown {
                view.set_cursor(cursor);
            }
        }
        if shown.is_none()
            && let Some(focus) = &self.extension_sidebars.focus
            && focus.is_focused(window)
        {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    /// The items that show or close each extension's sidebar.
    pub(in crate::browser) fn extension_sidebar_menu_entries(
        &self,
        cx: &Context<Self>,
    ) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let shown = self
            .shown_extension_sidebar()
            .map(|sidebar| sidebar.extension_id.clone());
        self.extension_sidebars
            .choices
            .iter()
            .map(|choice| {
                let label = if shown.as_deref() == Some(choice.id.as_str()) {
                    format!("Hide {} Sidebar", choice.name)
                } else {
                    format!("Show {} Sidebar", choice.name)
                };
                let id = choice.id.clone();
                Entry::item(
                    label,
                    on_browser(&browser, move |this, _, _| {
                        this.toggle_extension_sidebar(&id)
                    }),
                )
                .enabled(self.active_tab.is_some())
            })
            .collect()
    }

    pub(in crate::browser) fn toggle_extension_sidebar(&self, extension_id: &str) {
        if let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) {
            engine.toggle_extension_sidebar(tab, extension_id);
        }
    }

    fn close_shown_extension_sidebar(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if let (Some(engine), Some(tab)) = (&self.engine, self.shown_extension_sidebar_tab()) {
            engine.close_extension_sidebar(tab);
        }
    }

    fn extension_sidebar_width(&self, window: &Window) -> f32 {
        let max = (window.viewport_size().width.as_f32() / 2.).max(MIN_WIDTH);
        self.extension_sidebars
            .width
            .unwrap_or(DEFAULT_WIDTH)
            .clamp(MIN_WIDTH, max)
    }

    fn resize_extension_sidebar(
        &mut self,
        event: &DragMoveEvent<DraggedSidebarHandle>,
        on_left: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = event.bounds;
        let width = if on_left {
            event.event.position.x - bounds.left()
        } else {
            bounds.right() - event.event.position.x
        };
        let max = (window.viewport_size().width.as_f32() / 2.).max(MIN_WIDTH);
        let width = width.as_f32().clamp(MIN_WIDTH, max);
        if self.extension_sidebars.width != Some(width) {
            self.extension_sidebars.width = Some(width);
            self.save_ui_state(cx);
            cx.notify();
        }
    }

    fn handle_extension_sidebar_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(engine), Some(tab), Some(focus)) = (
            self.engine.clone(),
            self.shown_extension_sidebar_tab(),
            self.extension_sidebars.focus.clone(),
        ) else {
            return;
        };
        if !focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let text = keystroke
            .key_char
            .as_deref()
            .filter(|text| !crate::browser::text_input::is_dead_key_text(text));
        if text.is_some_and(|text| !text.is_empty()) {
            cx.stop_propagation();
        }
        engine.key_event(
            tab,
            KeyEventKind::Down,
            &keystroke.key,
            text,
            modifier_bits(&keystroke.modifiers),
            event.is_held,
        );
    }

    fn handle_extension_sidebar_key_up(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        let (Some(engine), Some(tab), Some(focus)) = (
            &self.engine,
            self.shown_extension_sidebar_tab(),
            &self.extension_sidebars.focus,
        ) else {
            return;
        };
        if !focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        engine.key_event(
            tab,
            KeyEventKind::Up,
            &keystroke.key,
            None,
            modifier_bits(&keystroke.modifiers),
            false,
        );
    }

    /// The sidebar sits on the side away from the vertical tabs.
    pub(in crate::browser) fn extension_sidebar_on_left(&self) -> bool {
        self.sidebar_on_right()
    }

    pub(in crate::browser) fn render_extension_sidebar(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sidebar = self.shown_extension_sidebar()?;
        let engine = self.engine.clone()?;
        let focus = self.extension_sidebars.focus.clone()?;
        let tab = sidebar.tab;
        let on_left = self.extension_sidebar_on_left();
        let background = self.page_background(tab);
        let width = self.extension_sidebar_width(window);

        let icon: AnyElement = match self.extension_icon(&sidebar.extension_id) {
            Some(icon) => img(icon).size(px(16.)).flex_none().into_any_element(),
            None => Icon::default()
                .data(crate::browser::EXTENSIONS_ICON)
                .size(px(14.))
                .text_color(theme.muted_text)
                .into_any_element(),
        };
        let header = div()
            .id("extension-sidebar-header")
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .pl_2()
            .pr_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.chrome)
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(sidebar.name.clone()),
            )
            .child(
                div()
                    .id("extension-sidebar-close")
                    .debug_selector(|| "extension-sidebar-close".into())
                    .size(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .hover(|this| this.bg(theme.hover))
                    .child(
                        Icon::new(IconName::X)
                            .size(px(14.))
                            .text_color(theme.muted_text),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_shown_extension_sidebar(window, cx)
                    })),
            );

        let state = self.extension_sidebars.state.clone();
        let content: AnyElement = match &self.extension_sidebars.view {
            Some(view) if self.extension_sidebars.layer.is_some() => {
                view.set_background(background, cx);
                div()
                    .size_full()
                    .relative()
                    .child(view.native_view())
                    .child(page_size_tracker(engine, tab, state))
                    .into_any_element()
            }
            _ => {
                let frame = sidebar
                    .frame
                    .as_ref()
                    .map(|(image, scale_factor)| PageFrame {
                        image: image.clone(),
                        scale_factor: *scale_factor,
                    });
                div()
                    .size_full()
                    .track_focus(&focus)
                    .child(page(
                        engine,
                        tab,
                        PageContents { frame, background },
                        sidebar.cursor.style(),
                        state,
                        focus.clone(),
                        PageSizing::FillsElement,
                    ))
                    .into_any_element()
            }
        };

        let handle = div()
            .id("extension-sidebar-handle")
            .debug_selector(|| "extension-sidebar-handle".into())
            .h_full()
            .w(px(HANDLE_WIDTH))
            .flex_none()
            .bg(theme.border)
            .cursor_col_resize()
            .hover(|this| this.bg(theme.accent.opacity(0.5)))
            .on_drag(DraggedSidebarHandle, |_, _, _, cx| {
                cx.new(|_| DraggedSidebarHandle)
            });

        let panel = div()
            .id("extension-sidebar")
            .debug_selector(|| "extension-sidebar".into())
            .relative()
            .h_full()
            .w(px(width))
            .flex_none()
            .flex()
            .flex_col()
            .key_context("Page")
            .on_key_down(cx.listener(Self::handle_extension_sidebar_key_down))
            .on_key_up(cx.listener(Self::handle_extension_sidebar_key_up))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _, window, cx| window.focus(&focus, cx)),
            )
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(content)
                    .children(self.render_extension_sidebar_dialog(tab, theme, cx)),
            );

        Some(
            div()
                .h_full()
                .flex_none()
                .flex()
                .on_drag_move(cx.listener(
                    move |this, event: &DragMoveEvent<DraggedSidebarHandle>, window, cx| {
                        this.resize_extension_sidebar(event, on_left, window, cx)
                    },
                ))
                .map(|this| {
                    if on_left {
                        this.child(panel).child(handle)
                    } else {
                        this.child(handle).child(panel)
                    }
                })
                .into_any_element(),
        )
    }
}
