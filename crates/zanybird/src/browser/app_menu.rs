//! The browser's menu, behind the button at the end of the toolbar: new windows, the downloads, the extensions, finding
//! in the page, the page's zoom and the settings.

use std::{cell::Cell, rc::Rc};

use gpui::{
    Anchor, AnyElement, App, Bounds, Context, MouseButton, Pixels, WeakEntity, Window, canvas, div,
    point, prelude::*, px,
};
use gpui_component::{Icon, menu::PopupMenu};
use gpui_kit_assets::IconName;

use super::{
    Browser, CloseDevTools, FindInPage, NewPrivateWindow, NewWindow, OpenDevTools, OpenSettings,
    Privacy, ShowDownloads, ShowExtensions, TakeScreenshot, ViewSource, page_popups::Entry,
    tabs::on_browser, toolbar_button,
};
use crate::{engine::Zoom, theme::Theme};

/// How wide the menu is, which leaves room for the zoom row's controls and the shortcuts.
const MENU_WIDTH: f32 = 260.;

#[derive(Default)]
pub(super) struct AppMenu {
    /// Where the button is, as last painted, which the menu hangs from.
    button_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The menu, while it is open.
    menu: Option<WeakEntity<PopupMenu>>,
    /// The press on the button closed the open menu, so the click that it starts does not open the menu again.
    closed_by_press: bool,
}

impl Browser {
    fn app_menu_is_open(&self) -> bool {
        let (Some(open), Some(menu)) = (self.open_page_popup_menu(), &self.app_menu.menu) else {
            return false;
        };
        open.downgrade() == *menu
    }

    /// The button at the end of the toolbar that opens the browser's menu, after the mark of a private window.
    pub(super) fn render_app_menu_button(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let bounds = self.app_menu.button_bounds.clone();
        let mut elements = Vec::new();
        if self.privacy == Privacy::Private {
            elements.push(
                div()
                    .id("private-window")
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .h(px(24.))
                    .rounded_full()
                    .bg(theme.hover)
                    .text_color(theme.muted_text)
                    .text_size(px(12.))
                    .child(Icon::new(IconName::VenetianMask).size(px(14.)))
                    .child("Private")
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(
                            "Pages in this window keep no history, and their cookies and data are gone once the last \
                             private window closes.",
                        )
                        .build(window, cx)
                    })
                    .into_any_element(),
            );
        }
        elements.push(
            toolbar_button("app-menu", IconName::Menu, true, theme)
                .relative()
                .when(self.app_menu_is_open(), |this| this.bg(theme.hover))
                .child(
                    canvas(move |button, _, _| bounds.set(button), |_, _, _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| {
                        this.app_menu.closed_by_press = this.app_menu_is_open();
                    }),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    if std::mem::take(&mut this.app_menu.closed_by_press) {
                        this.close_page_popup(cx);
                        return;
                    }
                    this.show_app_menu(window, cx);
                }))
                .into_any_element(),
        );
        elements
    }

    fn show_app_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browser = cx.entity().downgrade();
        let zoom_browser = browser.clone();
        let theme = self.theme;
        let entries = vec![
            Entry::item(
                "New Window",
                on_browser(&browser, |this, window, cx| {
                    this.new_window(&NewWindow, window, cx)
                }),
            )
            .shortcut(NewWindow),
            Entry::item(
                "New Private Window",
                on_browser(&browser, |this, window, cx| {
                    this.new_private_window(&NewPrivateWindow, window, cx)
                }),
            )
            .shortcut(NewPrivateWindow),
            Entry::Separator,
            Entry::item(
                "Downloads",
                on_browser(&browser, |this, window, cx| {
                    this.show_downloads(&ShowDownloads, window, cx)
                }),
            )
            .shortcut(ShowDownloads),
            Entry::Separator,
            Entry::item(
                "Extensions",
                on_browser(&browser, |this, window, cx| {
                    this.show_extensions(&ShowExtensions, window, cx)
                }),
            ),
            Entry::item(
                "Take Screenshot",
                on_browser(&browser, |this, window, cx| {
                    this.toggle_screenshot(window, cx)
                }),
            )
            .enabled(self.can_take_screenshot())
            .shortcut(TakeScreenshot),
            Entry::item(
                "Find in Page\u{2026}",
                on_browser(&browser, |this, window, cx| this.open_find_bar(window, cx)),
            )
            .enabled(self.active_tab.is_some())
            .shortcut(FindInPage),
            Entry::Custom(Rc::new(move |_, cx| zoom_row(&zoom_browser, theme, cx))),
            Entry::Separator,
            Entry::Submenu(
                "Developer".into(),
                vec![
                    Entry::item(
                        "View Page Source",
                        on_browser(&browser, |this, window, cx| {
                            this.view_source(&ViewSource, window, cx)
                        }),
                    )
                    .enabled(self.active_tab.is_some())
                    .shortcut(ViewSource),
                    Entry::item(
                        "Developer Tools",
                        on_browser(&browser, |this, window, cx| {
                            this.open_devtools(&OpenDevTools, window, cx)
                        }),
                    )
                    .shortcut(OpenDevTools),
                    Entry::item(
                        "Stop Developer Tools",
                        on_browser(&browser, |this, window, cx| {
                            this.close_devtools(&CloseDevTools, window, cx)
                        }),
                    )
                    .enabled(crate::hub::Hub::global(cx).devtools_port().is_some()),
                ],
            ),
            Entry::item(
                "Settings",
                on_browser(&browser, |this, window, cx| {
                    this.open_settings(&OpenSettings, window, cx)
                }),
            )
            .shortcut(OpenSettings),
        ];

        // The menu hangs from the button's bottom right corner, along the window's edge.
        let button = self.app_menu.button_bounds.get();
        let position = point(button.right(), button.bottom() + px(4.));
        let menu = self.show_chrome_menu_anchored(
            entries,
            position,
            Anchor::TopRight,
            px(MENU_WIDTH),
            window,
            cx,
        );
        self.app_menu.menu = Some(menu.downgrade());
    }
}

/// The zoom of the active tab's page, with the buttons that change it. Clicking the level sets it back to 100%.
fn zoom_row(browser: &WeakEntity<Browser>, theme: Theme, cx: &mut App) -> AnyElement {
    let zoom = browser
        .upgrade()
        .and_then(|browser| browser.read(cx).active_tab().map(|tab| tab.zoom));
    let enabled = zoom.is_some();
    let percent = format!("{}%", (zoom.unwrap_or(1.) * 100.).round() as i64);
    let button = |id: &'static str, child: AnyElement, zoom: Zoom| {
        let browser = browser.clone();
        div()
            .id(id)
            .h(px(24.))
            .min_w(px(28.))
            .px_1()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .when(enabled, |this| {
                this.cursor_pointer().hover(|this| this.bg(theme.hover))
            })
            .when(!enabled, |this| this.opacity(0.5))
            .child(child)
            .on_click(move |_, _, cx| {
                // The menu stays open, to zoom again.
                cx.stop_propagation();
                browser
                    .update(cx, |this, cx| {
                        this.with_active_tab(|engine, tab| engine.zoom(tab, zoom));
                        cx.notify();
                    })
                    .ok();
            })
    };
    div()
        .id("zoom-row")
        .flex_1()
        .flex()
        .items_center()
        .gap_1()
        // A click beside the buttons leaves the menu open, as one between them would.
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(div().flex_1().child("Zoom"))
        .child(button(
            "zoom-out",
            Icon::new(IconName::Minus).size(px(14.)).into_any_element(),
            Zoom::Out,
        ))
        .child(button(
            "zoom-reset",
            div()
                .min_w(px(36.))
                .flex()
                .justify_center()
                .child(percent)
                .into_any_element(),
            Zoom::Reset,
        ))
        .child(button(
            "zoom-in",
            Icon::new(IconName::Plus).size(px(14.)).into_any_element(),
            Zoom::In,
        ))
        .into_any_element()
}
