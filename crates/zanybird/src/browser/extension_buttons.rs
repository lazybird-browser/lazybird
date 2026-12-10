//! The toolbar buttons of extensions, and the popups they open.
//!
//! The buttons that the user put in the toolbar show there, with their badges; the menu of the extensions button lists
//! every extension's. A popup is a page of the extension that the engine shows in a page host of its own, whose remote
//! layer a native view under the button shows, as the page area shows a tab's.

use std::{num::NonZeroU32, sync::Arc};

use gpui::{
    Anchor, AnyElement, Context, MouseButton, Pixels, Point, RenderImage, SharedString, Window,
    anchored, deferred, div, img, point, prelude::*, px,
};
use gpui_component::Icon;

use super::{Browser, ShowExtensions, page_popups::Entry, tabs::on_browser, toolbar_button};
use crate::{
    engine::{ExtensionAction, ExtensionPopupEvent, TabId},
    page_view::PageView,
    theme::Theme,
};

pub(super) struct ToolbarExtension {
    id: SharedString,
    name: SharedString,
    title: SharedString,
    badge_text: SharedString,
    badge_background_color: Option<gpui::Hsla>,
    badge_text_color: Option<gpui::Hsla>,
    enabled: bool,
    pinned: bool,
    has_options_page: bool,
    icon: Option<Arc<RenderImage>>,
}

/// The popup of an extension that is open.
pub(super) struct OpenPopup {
    popup_tab: TabId,
    owner_tab: TabId,
    width: u32,
    height: u32,
    /// Where the popup's `corner` is: its top right under the button that opened it in the toolbar, or its bottom left
    /// above the button in the sidebar's footer.
    anchor: Point<Pixels>,
    corner: Anchor,
}

#[derive(Default)]
pub(super) struct ExtensionButtons {
    extensions: Vec<ToolbarExtension>,
    has_extensions: bool,
    popup: Option<OpenPopup>,
    pub(super) popup_view: Option<PageView>,
    popup_layer: Option<NonZeroU32>,
    /// Where the last button that the user clicked is, which its popup opens from.
    last_anchor: Option<(Point<Pixels>, Anchor)>,
    /// Where the popup was last painted, in the window, which its menus and dialogs open from.
    popup_origin: std::rc::Rc<std::cell::Cell<Option<Point<Pixels>>>>,
    /// What the popup's page asks of the user.
    pub(super) popup_dialog: Option<super::page_dialogs::PageDialog>,
}

impl Browser {
    pub(super) fn extension_actions_changed(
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
                name: action.name.into(),
                title: action.title.into(),
                badge_text: action.badge_text.into(),
                badge_background_color: action.badge_background_color,
                badge_text_color: action.badge_text_color,
                enabled: action.enabled,
                pinned: action.pinned,
                has_options_page: action.has_options_page,
                icon: action.icon.and_then(super::render_image),
            })
            .collect();
        cx.notify();
    }

    pub(super) fn extension_popup_changed(
        &mut self,
        event: ExtensionPopupEvent,
        popup_tab: TabId,
        owner_tab: TabId,
        size: (u32, u32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (width, height) = size;
        match event {
            ExtensionPopupEvent::Open => {
                let Some(engine) = self.engine.clone() else {
                    return;
                };
                if self.extension_buttons.popup_view.is_none() {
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
                let (anchor, corner) = self.extension_buttons.last_anchor.unwrap_or_else(|| {
                    (
                        point(
                            window.viewport_size().width - px(12.),
                            px(super::TOOLBAR_HEIGHT),
                        ),
                        Anchor::TopRight,
                    )
                });
                if let Some(view) = &self.extension_buttons.popup_view {
                    view.set_tab(Some(popup_tab));
                    view.set_remote_layer(self.extension_buttons.popup_layer);
                    window.focus(&view.focus_handle(cx), cx);
                }
                self.extension_buttons.popup = Some(OpenPopup {
                    popup_tab,
                    owner_tab,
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
                if self
                    .extension_buttons
                    .popup
                    .as_ref()
                    .is_some_and(|popup| popup.popup_tab == popup_tab)
                {
                    self.extension_buttons.popup = None;
                    self.extension_buttons.popup_dialog = None;
                    self.extension_buttons.popup_origin.set(None);
                    if self.page_popup_tab() == Some(popup_tab) {
                        self.close_page_popup(cx);
                    }
                    if let Some(view) = &self.extension_buttons.popup_view {
                        view.set_tab(None);
                    }
                    self.focus_page(window, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn extension_popup_layer_changed(&mut self, layer: Option<NonZeroU32>) {
        self.extension_buttons.popup_layer = layer;
        if let Some(view) = &self.extension_buttons.popup_view {
            view.set_remote_layer(layer);
        }
    }

    /// Where the open extension popup is in the window.
    pub(super) fn extension_popup_origin(&self) -> Option<Point<Pixels>> {
        self.extension_buttons.popup.as_ref()?;
        self.extension_buttons.popup_origin.get()
    }

    /// The tab that the open extension popup's page is, if a popup is open.
    pub(super) fn extension_popup_tab(&self) -> Option<TabId> {
        self.extension_buttons
            .popup
            .as_ref()
            .map(|popup| popup.popup_tab)
    }

    /// Sets the popup's cursor, if the tab is the popup's.
    pub(super) fn extension_popup_cursor_changed(&self, tab: TabId, cursor: gpui::CursorStyle) {
        if self
            .extension_buttons
            .popup
            .as_ref()
            .is_some_and(|popup| popup.popup_tab == tab)
            && let Some(view) = &self.extension_buttons.popup_view
        {
            view.set_cursor(cursor);
        }
    }

    fn close_extension_popup(&mut self) {
        if let (Some(popup), Some(engine)) = (&self.extension_buttons.popup, &self.engine) {
            engine.close_extension_popup(popup.owner_tab);
        }
    }

    fn click_extension(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) else {
            return;
        };
        // The popup opens from the pointer, which is on the button, or on the extensions button's menu.
        let anchor = self.extension_button_anchor(window);
        self.extension_buttons.last_anchor = Some(anchor);
        engine.click_extension_action(tab, id);
        cx.notify();
    }

    /// Where a popup or a menu opens from the button under the pointer: under it in the toolbar, with its right edge by
    /// the button's, or above it in the sidebar's footer, with its left edge by the button's.
    fn extension_button_anchor(&self, window: &Window) -> (Point<Pixels>, Anchor) {
        let pointer = window.mouse_position();
        if self.toolbar_in_sidebar() {
            let top_of_footer = window.viewport_size().height - px(super::sidebar::FOOTER_HEIGHT);
            (
                point(pointer.x - px(14.), top_of_footer + px(4.)),
                Anchor::BottomLeft,
            )
        } else {
            (
                point(pointer.x + px(14.), px(super::TOOLBAR_HEIGHT - 4.)),
                Anchor::TopRight,
            )
        }
    }

    fn show_extension_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(extension) = self.extension_buttons.extensions.get(index) else {
            return;
        };
        let browser = cx.entity().downgrade();
        let id = extension.id.to_string();
        let pinned = extension.pinned;
        let entries = vec![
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
            Entry::item(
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
            ),
            Entry::Separator,
            Entry::item(
                "Manage Extensions",
                on_browser(&browser, |this, window, cx| {
                    this.show_extensions(&ShowExtensions, window, cx)
                }),
            ),
        ];
        self.show_chrome_menu(entries, window, cx);
    }

    /// The menu of the extensions button: every extension's button, and a way to put each in the toolbar.
    fn show_extensions_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browser = cx.entity().downgrade();
        let mut entries: Vec<Entry> = self
            .extension_buttons
            .extensions
            .iter()
            .map(|extension| {
                let id = extension.id.to_string();
                Entry::item(
                    extension.name.clone(),
                    on_browser(&browser, move |this, window, cx| {
                        this.click_extension(&id, window, cx)
                    }),
                )
                .enabled(extension.enabled)
                .checked(extension.pinned)
            })
            .collect();
        if entries.is_empty() {
            entries.push(Entry::Label("No extension has a button".into()));
        } else {
            entries.push(Entry::Separator);
            entries.push(Entry::Submenu(
                "Pin to Toolbar".into(),
                self.extension_buttons
                    .extensions
                    .iter()
                    .map(|extension| {
                        let id = extension.id.to_string();
                        let pinned = extension.pinned;
                        Entry::item(
                            extension.name.clone(),
                            on_browser(&browser, move |this, _, _| {
                                if let Some(engine) = &this.engine {
                                    engine.set_extension_pinned(&id, !pinned);
                                }
                            }),
                        )
                        .checked(pinned)
                    })
                    .collect(),
            ));
        }
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            "Manage Extensions",
            on_browser(&browser, |this, window, cx| {
                this.show_extensions(&ShowExtensions, window, cx)
            }),
        ));
        // The menu opens from the button, as the popups it opens do.
        let (position, corner) = self.extension_button_anchor(window);
        self.extension_buttons.last_anchor = Some((position, corner));
        self.show_chrome_menu_anchored(entries, position, corner, px(200.), window, cx);
    }

    pub(super) fn render_extension_toolbar_buttons(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let buttons = &self.extension_buttons;
        let mut elements: Vec<AnyElement> =
            buttons
                .extensions
                .iter()
                .enumerate()
                .filter(|(_, extension)| extension.pinned)
                .map(|(index, extension)| {
                    let id = extension.id.clone();
                    let title = if extension.title.is_empty() {
                        extension.name.clone()
                    } else {
                        extension.title.clone()
                    };
                    let icon: AnyElement = match extension.icon.clone() {
                        Some(icon) => img(icon).size(px(16.)).into_any_element(),
                        None => Icon::default()
                            .data(super::EXTENSIONS_ICON)
                            .size(px(16.))
                            .into_any_element(),
                    };
                    let badge = (!extension.badge_text.is_empty()).then(|| {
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
                            .bg(extension.badge_background_color.unwrap_or(theme.accent))
                            .text_color(extension.badge_text_color.unwrap_or(gpui::white()))
                            .text_size(px(9.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(extension.badge_text.clone())
                    });
                    div()
                        .id(("extension", index))
                        .relative()
                        .size(px(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .occlude()
                        .when(extension.enabled, |this| {
                            this.cursor_pointer().hover(|this| this.bg(theme.hover))
                        })
                        .when(!extension.enabled, |this| this.opacity(0.4))
                        .child(icon)
                        .children(badge)
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(title.clone()).build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.click_extension(&id, window, cx)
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
            elements.push(
                toolbar_button(
                    "extensions",
                    Icon::default().data(super::EXTENSIONS_ICON),
                    true,
                    theme,
                )
                .on_click(cx.listener(|this, _, window, cx| this.show_extensions_menu(window, cx)))
                .into_any_element(),
            );
        }
        elements
    }

    /// The popup that is open, under its button, over a scrim that closes it when clicked.
    pub(super) fn render_extension_popup(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let popup = self.extension_buttons.popup.as_ref()?;
        let view = self.extension_buttons.popup_view.as_ref()?;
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
                        cx.listener(|this, _, _, _| this.close_extension_popup()),
                    )
                    .child(
                        anchored()
                            .anchor(popup.corner)
                            .position(popup.anchor)
                            .snap_to_window_with_margin(px(8.))
                            .child(
                                div()
                                    .id("extension-popup")
                                    .w(width)
                                    .h(height)
                                    .rounded_lg()
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(theme.border)
                                    .shadow_xl()
                                    .bg(gpui::white())
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .relative()
                                    .child(view.native_view())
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
}
