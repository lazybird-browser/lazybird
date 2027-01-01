//! The toolbar shows the buttons that the user pinned, with their badges. The panel of the extensions button lists all
//! buttons, and the extensions that have no button but items for the Tools menu. From the panel, the user opens the
//! popup of an extension or pins its button.
//!
//! A popup is a page of the extension. The engine shows it in a page host of its own. On macOS, a native view under the
//! button shows the remote layer of that page host, as the page area does for a tab. Elsewhere, the popup shows copies
//! of the page's frames.

use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::Rc,
    sync::Arc,
};

use gpui::{
    Anchor, AnyElement, Bounds, ClickEvent, Context, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Point, RenderImage, SharedString, Window, anchored, canvas, deferred,
    div, img, point, prelude::*, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::browser::{
    Browser, ShowExtensions, page_popups::Entry, tabs::on_browser, toolbar_button,
};
use crate::{
    engine::{
        ExtensionAction, ExtensionButton, ExtensionClick, ExtensionMenuOwner, ExtensionPopupChange,
        ExtensionPopupEvent, PageCursor, TabId,
    },
    extension_colors::badge_colors,
    page::{PageContents, PageFrame, PageSizing, PageState, modifier_bits, page},
    page_view::PageView,
    theme::Theme,
};

pub(in crate::browser) struct ToolbarExtension {
    id: SharedString,
    /// `None` for an extension that shows in the panel only for its tools.
    button: Option<ExtensionButton>,
    pub(in crate::browser) name: SharedString,
    title: SharedString,
    badge_text: SharedString,
    badge_background_color: Option<gpui::Hsla>,
    badge_text_color: Option<gpui::Hsla>,
    enabled: bool,
    pinned: bool,
    has_options_page: bool,
    icon: Option<Arc<RenderImage>>,
}

pub(in crate::browser) struct OpenPopup {
    popup_tab: TabId,
    owner_tab: TabId,
    extension_id: SharedString,
    width: u32,
    height: u32,
    /// The position of `corner`, in window coordinates. In the toolbar, the top right corner is under the button that
    /// opened the popup. In the sidebar's footer, the bottom left corner is above the button.
    anchor: Point<Pixels>,
    corner: Anchor,
}

#[derive(Default)]
pub(in crate::browser) struct ExtensionButtons {
    pub(in crate::browser) extensions: Vec<ToolbarExtension>,
    has_extensions: bool,
    popup: Option<OpenPopup>,
    /// The popup has a native view where the main pane has one.
    popup_view: Option<PageView>,
    popup_layer: Option<NonZeroU32>,
    /// Where the popup has no native view, its focus, frame, cursor and input state.
    popup_focus: Option<FocusHandle>,
    pub(in crate::browser) popup_frame: Option<(Arc<RenderImage>, f32)>,
    popup_cursor: PageCursor,
    popup_state: Rc<RefCell<PageState>>,
    /// The engine opens the popup later. So this keeps the position of the last button that the user clicked, for the
    /// popup to open from.
    last_anchor: Option<(Point<Pixels>, Anchor)>,
    /// The position where the popup was last painted, in window coordinates. The menus and dialogs of the popup open
    /// from it.
    popup_origin: std::rc::Rc<std::cell::Cell<Option<Point<Pixels>>>>,
    /// The color of the popup's page, as the engine reported it.
    pub(in crate::browser) popup_background: Option<gpui::Hsla>,

    pub(in crate::browser) popup_dialog: Option<crate::browser::prompts::dialogs::PageDialog>,
    /// The bounds where the extensions button was last painted. The panel, and the popups that open from the panel,
    /// hang from them.
    button_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// `Some` while the panel shows. The handle takes the keyboard focus in the panel.
    panel: Option<FocusHandle>,
}

/// Ladybird's about:extensions shows the name in the manifest. Sometimes that name is in lower case, and the title of
/// the button is the same name with capitals, such as "readeck" and "Readeck". Then the browser shows the title. A
/// title that says more, as many titles do, shows only in the tooltip of the button.
fn display_name(name: &str, title: &str) -> SharedString {
    if !title.is_empty() && title != name && title.to_lowercase() == name.to_lowercase() {
        title.to_owned().into()
    } else {
        name.to_owned().into()
    }
}

impl Browser {
    /// The name of the extension whose popup is open, as its button shows it.
    pub(in crate::browser) fn extension_popup_name(&self) -> Option<SharedString> {
        let popup = self.extension_buttons.popup.as_ref()?;
        self.extension_buttons
            .extensions
            .iter()
            .find(|extension| extension.id == popup.extension_id)
            .map(|extension| extension.name.clone())
    }

    /// The icon of the extension's toolbar button, if it has one.
    pub(in crate::browser) fn extension_icon(
        &self,
        extension_id: &str,
    ) -> Option<Arc<RenderImage>> {
        self.extension_buttons
            .extensions
            .iter()
            .find(|extension| extension.id == extension_id)
            .and_then(|extension| extension.icon.clone())
    }

    pub(in crate::browser) fn automation_extensions(&self) -> serde_json::Value {
        self.extension_buttons
            .extensions
            .iter()
            .map(|extension| {
                serde_json::json!({
                    "id": extension.id.as_ref(),
                    "badge": extension.badge_text.as_ref(),
                    "title": extension.title.as_ref(),
                })
            })
            .collect()
    }

    pub(in crate::browser) fn extension_actions_changed(
        &mut self,
        actions: Vec<ExtensionAction>,
        has_extensions: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = std::mem::take(&mut self.extension_buttons.extensions);
        for extension in previous {
            if let Some(icon) = extension.icon {
                cx.drop_image(icon, Some(window));
            }
        }
        self.extension_buttons.has_extensions = has_extensions;
        self.extension_buttons.extensions = actions
            .into_iter()
            .map(|action| ToolbarExtension {
                id: action.id.into(),
                button: action.button,
                name: display_name(&action.name, &action.title),
                title: action.title.into(),
                badge_text: action.badge_text.into(),
                badge_background_color: action.badge_background_color,
                badge_text_color: action.badge_text_color,
                enabled: action.enabled,
                pinned: action.pinned,
                has_options_page: action.has_options_page,
                icon: action.icon.and_then(crate::browser::render_image),
            })
            .collect();
        cx.notify();
    }

    pub(in crate::browser) fn extension_popup_changed(
        &mut self,
        change: ExtensionPopupChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ExtensionPopupChange {
            event,
            popup_tab,
            owner_tab,
            extension_id,
            width,
            height,
        } = change;
        match event {
            ExtensionPopupEvent::Open => {
                let Some(engine) = self.engine.clone() else {
                    return;
                };
                if self.page_view.is_some() && self.extension_buttons.popup_view.is_none() {
                    match PageView::new(engine.clone(), window, cx) {
                        Ok(view) => self.extension_buttons.popup_view = Some(view),
                        Err(error) => {
                            log::error!(
                                "Unable to make the view of an extension's popup: {error:#}"
                            );
                            engine.close_extension_popup(owner_tab);
                            return;
                        }
                    }
                }
                if self.extension_buttons.popup_view.is_none()
                    && self.extension_buttons.popup_focus.is_none()
                {
                    self.extension_buttons.popup_focus = Some(cx.focus_handle());
                }
                let (anchor, corner) = self.extension_buttons.last_anchor.unwrap_or_else(|| {
                    (
                        point(
                            window.viewport_size().width - px(12.),
                            px(crate::browser::TOOLBAR_HEIGHT),
                        ),
                        Anchor::TopRight,
                    )
                });
                if let Some(view) = &self.extension_buttons.popup_view {
                    view.set_tab(Some(popup_tab));
                    view.set_remote_layer(self.extension_buttons.popup_layer);
                }
                self.extension_buttons
                    .popup_state
                    .borrow_mut()
                    .forget_reported_size();
                self.extension_buttons.popup_cursor = PageCursor::default();
                self.extension_buttons.popup_background = None;
                if let Some(focus) = self.extension_popup_focus(cx) {
                    window.focus(&focus, cx);
                }
                self.extension_buttons.popup = Some(OpenPopup {
                    popup_tab,
                    owner_tab,
                    extension_id: extension_id.into(),
                    width,
                    height,
                    anchor,
                    corner,
                });
                engine.extension_popup_shown(popup_tab);
            }
            ExtensionPopupEvent::Resize => {
                if let Some(popup) = &mut self.extension_buttons.popup
                    && popup.popup_tab == popup_tab
                {
                    popup.width = width;
                    popup.height = height;
                }
            }
            ExtensionPopupEvent::Close => {
                if self.extension_popup_tab() == Some(popup_tab) {
                    self.hide_extension_popup(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn hide_extension_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.extension_buttons.popup.take() else {
            return;
        };
        self.extension_buttons.popup_dialog = None;
        self.extension_buttons.popup_origin.set(None);
        self.extension_buttons.popup_background = None;
        if self.page_popup_tab() == Some(popup.popup_tab) {
            self.close_page_popup(cx);
        }
        if let Some(view) = &self.extension_buttons.popup_view {
            view.set_tab(None);
        }
        if let Some((frame, _)) = self.extension_buttons.popup_frame.take() {
            cx.drop_image(frame, Some(window));
        }
        self.focus_page(window, cx);
        cx.notify();
    }

    pub(in crate::browser) fn extension_popup_layer_changed(&mut self, layer: Option<NonZeroU32>) {
        self.extension_buttons.popup_layer = layer;
        if let Some(view) = &self.extension_buttons.popup_view {
            view.set_remote_layer(layer);
        }
    }

    /// The native view's focus, where the popup has a native view.
    pub(in crate::browser) fn extension_popup_focus(&self, cx: &gpui::App) -> Option<FocusHandle> {
        match &self.extension_buttons.popup_view {
            Some(view) => Some(view.focus_handle(cx)),
            None => self.extension_buttons.popup_focus.clone(),
        }
    }

    /// In window coordinates. `None` when no popup is open, or when the popup was not painted yet.
    pub(in crate::browser) fn extension_popup_origin(&self) -> Option<Point<Pixels>> {
        self.extension_buttons.popup.as_ref()?;
        self.extension_buttons.popup_origin.get()
    }

    pub(in crate::browser) fn extension_popup_tab(&self) -> Option<TabId> {
        self.extension_buttons
            .popup
            .as_ref()
            .map(|popup| popup.popup_tab)
    }

    pub(in crate::browser) fn extension_popup_cursor_changed(
        &mut self,
        tab: TabId,
        cursor: &PageCursor,
    ) {
        if self.extension_popup_tab() != Some(tab) {
            return;
        }
        self.extension_buttons.popup_cursor = cursor.clone();
        if let Some(view) = &self.extension_buttons.popup_view {
            view.set_cursor(cursor);
        }
    }

    /// The popup hides at once. The engine takes the popup's page away before it says that the popup closed, and the
    /// popup would show its empty view until then.
    fn close_extension_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(popup), Some(engine)) = (&self.extension_buttons.popup, &self.engine) {
            engine.close_extension_popup(popup.owner_tab);
        }
        self.hide_extension_popup(window, cx);
    }

    pub(in crate::browser) fn click_extension(
        &mut self,
        id: &str,
        click: ExtensionClick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) else {
            return;
        };
        // The popup opens from the button under the pointer.
        let anchor = self.extension_button_anchor(window);
        self.extension_buttons.last_anchor = Some(anchor);
        engine.click_extension_action(tab, id, click);
        cx.notify();
    }

    /// A popup that opens from the panel hangs from the extensions button. A popup that opens from its own button hangs
    /// from that button.
    fn click_extension_in_panel(
        &mut self,
        id: &str,
        click: ExtensionClick,
        cx: &mut Context<Self>,
    ) {
        let (Some(engine), Some(tab)) = (self.engine.clone(), self.active_tab) else {
            return;
        };
        self.extension_buttons.last_anchor = Some(self.extensions_button_anchor());
        self.close_extensions_panel(cx);
        engine.click_extension_action(tab, id, click);
    }

    /// In the toolbar, the panel and its popups hang under the button, with their right edges at the right edge of the
    /// button. In the sidebar's footer, they are above the button, with their left edges at its left edge.
    fn extensions_button_anchor(&self) -> (Point<Pixels>, Anchor) {
        let button = self.extension_buttons.button_bounds.get();
        if self.toolbar_in_sidebar() {
            (
                point(button.left(), button.top() - px(6.)),
                Anchor::BottomLeft,
            )
        } else {
            (
                point(button.right(), button.bottom() + px(6.)),
                Anchor::TopRight,
            )
        }
    }

    /// A popup or a menu opens from the button under the pointer. In the toolbar, it hangs under the button, with its
    /// right edge near the right edge of the button. In the sidebar's footer, it is above the button, with its left
    /// edge near the left edge of the button.
    fn extension_button_anchor(&self, window: &Window) -> (Point<Pixels>, Anchor) {
        let pointer = window.mouse_position();
        if self.toolbar_in_sidebar() {
            let top_of_footer =
                window.viewport_size().height - px(crate::browser::sidebar::FOOTER_HEIGHT);
            (
                point(pointer.x - px(14.), top_of_footer + px(4.)),
                Anchor::BottomLeft,
            )
        } else {
            (
                point(pointer.x + px(14.), px(crate::browser::TOOLBAR_HEIGHT - 4.)),
                Anchor::TopRight,
            )
        }
    }

    pub(in crate::browser) fn extension_button_index(
        &self,
        id: &str,
        button: Option<ExtensionButton>,
    ) -> Option<usize> {
        self.extension_buttons
            .extensions
            .iter()
            .position(|extension| extension.id == id && extension.button == button)
    }

    pub(in crate::browser) fn show_extension_menu(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(extension) = self.extension_buttons.extensions.get(index) else {
            return;
        };
        let browser = cx.entity().downgrade();
        let id = extension.id.to_string();
        let pinned = extension.pinned;
        let button = extension.button;
        let owner = match button {
            Some(button) => ExtensionMenuOwner::Button(id.clone(), button),
            None => ExtensionMenuOwner::Tools(id.clone()),
        };
        let mut entries = vec![
            Entry::Label(extension.name.clone()),
            Entry::Separator,
            Entry::item(
                "Options\u{2026}",
                on_browser(&browser, {
                    let id = id.clone();
                    move |this, _, _| {
                        if let (Some(engine), Some(tab)) = (&this.engine, this.active_tab) {
                            engine.open_extension_options(tab, &id);
                        }
                    }
                }),
            )
            .enabled(extension.has_options_page),
        ];
        if button.is_some() {
            entries.push(Entry::item(
                if pinned {
                    "Unpin from Toolbar"
                } else {
                    "Pin to Toolbar"
                },
                on_browser(&browser, move |this, _, _| {
                    if let Some(engine) = &this.engine {
                        engine.set_extension_pinned(&id, !pinned);
                    }
                }),
            ));
        }
        entries.extend([
            Entry::Separator,
            Entry::item(
                "Manage Extensions",
                on_browser(&browser, |this, window, cx| {
                    this.show_extensions(&ShowExtensions, window, cx)
                }),
            ),
        ]);
        let contents = self.with_extension_items(entries, self.active_tab, owner);
        self.show_chrome_menu(contents, window, cx);
    }

    pub(in crate::browser) fn toggle_extensions_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.extension_buttons.panel.is_some() {
            self.close_extensions_panel(cx);
            return;
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.extension_buttons.panel = Some(focus);
        if let Some(engine) = &self.engine {
            engine.send_extension_actions();
        }
        cx.notify();
    }

    fn close_extensions_panel(&mut self, cx: &mut Context<Self>) {
        if self.extension_buttons.panel.take().is_some() {
            cx.notify();
        }
    }

    pub(in crate::browser) fn render_extensions_panel(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let focus = self.extension_buttons.panel.as_ref()?;
        let (position, corner) = self.extensions_button_anchor();
        let rows: Vec<AnyElement> = self
            .extension_buttons
            .extensions
            .iter()
            .enumerate()
            .map(|(index, extension)| self.render_extensions_panel_row(index, extension, theme, cx))
            .collect();
        let card = div()
            .id("extensions-panel")
            .debug_selector(|| "extensions-panel".into())
            .track_focus(focus)
            .occlude()
            .w(px(320.))
            .p_1p5()
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_xl()
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // A menu that the panel opened gets the press that picks an item. That press is outside the panel, but the
            // panel must stay open. The extensions button closes the panel itself. If this also closed the panel, the
            // click on the button would open it again.
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                let on_button = this
                    .extension_buttons
                    .button_bounds
                    .get()
                    .contains(&event.position);
                if !this.page_popup_is_open() && !on_button {
                    this.close_extensions_panel(cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_extensions_panel(cx);
                    this.focus_page(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .py_1p5()
                    .text_center()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Extensions"),
            )
            .child(div().mx_1().mb_1().h(px(1.)).bg(theme.border))
            .when(rows.is_empty(), |this| {
                this.child(
                    div()
                        .px_2()
                        .py_2()
                        .text_color(theme.muted_text)
                        .child("No extension has a button"),
                )
            })
            .children(rows)
            .child(div().mx_1().my_1().h(px(1.)).bg(theme.border))
            .child(
                div()
                    .id("extensions-panel-get-more")
                    .debug_selector(|| "extensions-panel-get-more".into())
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .hover(|this| this.bg(theme.hover))
                    .child("Get More Extensions\u{2026}")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_extensions_panel(cx);
                        this.open_firefox_add_ons_site(window, cx);
                    })),
            )
            .child(
                div()
                    .id("extensions-panel-manage")
                    .debug_selector(|| "extensions-panel-manage".into())
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .hover(|this| this.bg(theme.hover))
                    .child("Manage Extensions")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_extensions_panel(cx);
                        this.show_extensions(&ShowExtensions, window, cx);
                    })),
            );
        Some(
            deferred(
                anchored()
                    .anchor(corner)
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    fn render_extensions_panel_row(
        &self,
        index: usize,
        extension: &ToolbarExtension,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = extension.id.clone();
        let pinned = extension.pinned;
        let enabled = extension.enabled;
        let button = extension.button;
        // Two rows of one extension would otherwise read the same.
        let is_second_button = index
            .checked_sub(1)
            .is_some_and(|previous| self.extension_buttons.extensions[previous].id == id);
        let label: SharedString = if is_second_button {
            format!("{} (Page Action)", extension.name).into()
        } else {
            extension.name.clone()
        };
        let icon: AnyElement = match extension.icon.clone() {
            Some(icon) => img(icon).size(px(24.)).into_any_element(),
            None => Icon::default()
                .data(crate::browser::EXTENSIONS_ICON)
                .size(px(20.))
                .text_color(theme.muted_text)
                .into_any_element(),
        };
        let small_button = |element_id: (&'static str, usize), icon: Icon| {
            div()
                .id(element_id)
                .size(px(26.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .hover(|this| this.bg(theme.selection))
                .child(icon.size(px(14.)))
        };
        let pin_label = if pinned {
            "Unpin from Toolbar"
        } else {
            "Pin to Toolbar"
        };
        div()
            .id(("extensions-panel-row", index))
            .debug_selector(move || format!("extensions-panel-row-{index}"))
            .group("extensions-panel-row")
            .h(px(44.))
            .px_2()
            .flex()
            .items_center()
            .gap_2p5()
            .rounded_md()
            .when(enabled, |this| this.hover(|this| this.bg(theme.hover)))
            .child(
                div()
                    .size(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!enabled, |this| this.opacity(0.5))
                    .child(icon),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .when(!enabled, |this| this.opacity(0.5))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    )
                    .when(!enabled, |this| {
                        this.child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_text)
                                .child("Can't run on this page"),
                        )
                    }),
            )
            .children(button.is_some().then(|| {
                small_button(("extensions-panel-pin", index), Icon::new(IconName::Pin))
                    .debug_selector(move || format!("extensions-panel-pin-{index}"))
                    .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .text_color(if pinned {
                        theme.accent
                    } else {
                        theme.muted_text
                    })
                    .when(!pinned, |this| {
                        this.opacity(0.)
                            .group_hover("extensions-panel-row", |style| style.opacity(1.))
                    })
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(pin_label).build(window, cx)
                    })
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(engine) = &this.engine {
                                engine.set_extension_pinned(&id, !pinned);
                            }
                        }
                    }))
            }))
            .child(
                small_button(
                    ("extensions-panel-more", index),
                    Icon::new(IconName::Ellipsis),
                )
                .debug_selector(move || format!("extensions-panel-more-{index}"))
                .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                .text_color(theme.muted_text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_extension_menu(index, window, cx);
                })),
            )
            .when(button.is_none(), |this| {
                this.on_click(cx.listener(move |this, _, window, cx| {
                    this.show_extension_menu(index, window, cx)
                }))
            })
            .when_some(button.filter(|_| enabled), |this, button| {
                let middle_clicked_id = id.clone();
                this.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    let click = ExtensionClick {
                        button,
                        is_middle_click: false,
                        modifiers: modifier_bits(&event.modifiers()),
                    };
                    this.click_extension_in_panel(&id, click, cx)
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let click = ExtensionClick {
                            button,
                            is_middle_click: true,
                            modifiers: modifier_bits(&event.modifiers),
                        };
                        this.click_extension_in_panel(&middle_clicked_id, click, cx)
                    }),
                )
            })
            .into_any_element()
    }
    pub(in crate::browser) fn render_extension_toolbar_buttons(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let buttons = &self.extension_buttons;
        let mut elements: Vec<AnyElement> = buttons
            .extensions
            .iter()
            .enumerate()
            .filter(|(_, extension)| extension.pinned)
            .filter_map(|(index, extension)| Some((index, extension, extension.button?)))
            .map(|(index, extension, button)| {
                let id = extension.id.clone();
                let title = if extension.title.is_empty() {
                    extension.name.clone()
                } else {
                    extension.title.clone()
                };
                let icon: AnyElement = match extension.icon.clone() {
                    Some(icon) => img(icon).size(px(16.)).into_any_element(),
                    None => Icon::default()
                        .data(crate::browser::EXTENSIONS_ICON)
                        .size(px(16.))
                        .into_any_element(),
                };
                let badge = (!extension.badge_text.is_empty()).then(|| {
                    let (background, text_color) = badge_colors(
                        extension.badge_background_color,
                        extension.badge_text_color,
                        theme.accent,
                    );
                    div()
                        .absolute()
                        .right(px(-2.))
                        .bottom(px(1.))
                        .min_w(px(14.))
                        .h(px(12.))
                        .px(px(2.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .bg(background)
                        .text_color(text_color)
                        .text_size(px(9.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(extension.badge_text.clone())
                });
                div()
                    .id(("extension", index))
                    .debug_selector(move || format!("extension-{index}"))
                    .relative()
                    .size(px(28.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .occlude()
                    .when(extension.enabled, |this| {
                        this.hover(|this| this.bg(theme.hover))
                    })
                    .when(!extension.enabled, |this| this.opacity(0.4))
                    .child(icon)
                    .children(badge)
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(title.clone()).build(window, cx)
                    })
                    .when(extension.enabled, |this| {
                        let id = id.clone();
                        this.on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                let click = ExtensionClick {
                                    button,
                                    is_middle_click: true,
                                    modifiers: modifier_bits(&event.modifiers),
                                };
                                this.click_extension(&id, click, window, cx)
                            }),
                        )
                    })
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        let click = ExtensionClick {
                            button,
                            is_middle_click: false,
                            modifiers: modifier_bits(&event.modifiers()),
                        };
                        this.click_extension(&id, click, window, cx)
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.show_extension_menu(index, window, cx)
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        if buttons.has_extensions {
            let bounds = self.extension_buttons.button_bounds.clone();
            elements.push(
                toolbar_button(
                    "extensions",
                    Icon::default().data(crate::browser::EXTENSIONS_ICON),
                    true,
                    theme,
                )
                .relative()
                .when(self.extension_buttons.panel.is_some(), |this| {
                    this.bg(theme.hover)
                })
                .child(
                    canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .on_click(
                    cx.listener(|this, _, window, cx| this.toggle_extensions_panel(window, cx)),
                )
                .into_any_element(),
            );
        }
        elements
    }

    pub(in crate::browser) fn render_extension_popup(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let popup = self.extension_buttons.popup.as_ref()?;
        let engine = self.engine.clone()?;
        // Where the page has no frame, the popup shows the page's color. So the popup shows no other color while it
        // opens, and while the engine takes its page away as it closes.
        let background = self.page_background(popup.popup_tab);
        if let Some(view) = &self.extension_buttons.popup_view {
            view.set_background(background, cx);
        }
        let content: AnyElement = match (
            &self.extension_buttons.popup_view,
            &self.extension_buttons.popup_focus,
        ) {
            (Some(view), _) if self.extension_buttons.popup_layer.is_some() => {
                view.native_view().into_any_element()
            }
            (Some(view), _) => self.render_popup_frames(engine, view.focus_handle(cx)),
            (None, Some(focus)) => self.render_popup_frames(engine, focus.clone()),
            (None, None) => return None,
        };
        let (width, height) = (px(popup.width as f32), px(popup.height as f32));
        Some(
            deferred(
                div()
                    .id("extension-popup-scrim")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.close_extension_popup(window, cx)),
                    )
                    .child(
                        anchored()
                            .anchor(popup.corner)
                            .position(popup.anchor)
                            .snap_to_window_with_margin(px(8.))
                            .child(
                                div()
                                    .id("extension-popup")
                                    .debug_selector(|| "extension-popup".into())
                                    .w(width)
                                    .h(height)
                                    .rounded_lg()
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(theme.border)
                                    .shadow_xl()
                                    .bg(background)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .relative()
                                    .child(content)
                                    .child({
                                        let origin = self.extension_buttons.popup_origin.clone();
                                        gpui::canvas(
                                            |_, _, _| {},
                                            move |bounds, _, _, _| origin.set(Some(bounds.origin)),
                                        )
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size_full()
                                    }),
                            ),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    fn render_popup_frames(&self, engine: crate::engine::Engine, focus: FocusHandle) -> AnyElement {
        let Some(popup) = &self.extension_buttons.popup else {
            return gpui::Empty.into_any_element();
        };
        let frame = self
            .extension_buttons
            .popup_frame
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
                popup.popup_tab,
                PageContents {
                    frame,
                    background: self.page_background(popup.popup_tab),
                },
                self.extension_buttons.popup_cursor.style(),
                self.extension_buttons.popup_state.clone(),
                focus,
                PageSizing::SetByEngine,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::display_name;

    #[test]
    fn the_title_names_an_extension_whose_name_differs_only_in_case() {
        assert_eq!(display_name("readeck", "Readeck"), "Readeck");
        assert_eq!(
            display_name("uBlock Origin", "uBlock Origin (3 blocked)"),
            "uBlock Origin"
        );
        assert_eq!(display_name("Imagus", ""), "Imagus");
    }
}
