use std::{cell::Cell, rc::Rc};

use gpui::{
    Anchor, AnyElement, App, Bounds, Context, MouseButton, Pixels, WeakEntity, Window, canvas, div,
    point, prelude::*, px,
};
use gpui_component::{ActiveTheme as _, Icon, menu::PopupMenu};
use gpui_kit_assets::IconName;

use super::{
    Browser, CloseDevTools, CopySystemInfo, FindInPage, NewPrivateWindow, NewTab, NewWindow,
    OpenDevTools, OpenSettings, Privacy, ReportIssue, ShowBookmarks, ShowDownloads, ShowExtensions,
    ShowHistory, ShowSync, TakeScreenshot, ViewSource, page_popups::Entry,
    sync_dialog::sync_menu_status, tabs::on_browser, toolbar_button,
};
use crate::{
    engine::Zoom,
    sync::SyncClient,
    theme::Theme,
    updates::{NIGHTLY_PAGE, UpdateState, Updates},
};

/// The width leaves room for the controls of the zoom row and for the shortcuts.
const MENU_WIDTH: f32 = 260.;

#[derive(Default)]
pub(super) struct AppMenu {
    /// The button's bounds at the last paint. The menu hangs from them.
    button_bounds: Rc<Cell<Bounds<Pixels>>>,

    menu: Option<WeakEntity<PopupMenu>>,
    /// The press on the button closed the open menu. So the click that the press starts must not open the menu again.
    closed_by_press: bool,
}

impl Browser {
    fn app_menu_is_open(&self) -> bool {
        let (Some(open), Some(menu)) = (self.open_page_popup_menu(), &self.app_menu.menu) else {
            return false;
        };
        open.downgrade() == *menu
    }

    pub(super) fn render_app_menu_button(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let bounds = self.app_menu.button_bounds.clone();
        let mut elements: Vec<AnyElement> =
            self.render_update_button(theme, cx).into_iter().collect();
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
                            "Pages in this window keep no history and their cookies and data are gone once the last \
                             private window is closed.",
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
                .when(SyncClient::has_unseen_problem(cx), |this| {
                    this.child(
                        div()
                            .debug_selector(|| "app-menu-problem".into())
                            .absolute()
                            .top(px(1.))
                            .right(px(1.))
                            .rounded_full()
                            .bg(theme.chrome)
                            .text_color(cx.theme().danger)
                            .child(Icon::new(IconName::CircleX).size(px(12.))),
                    )
                })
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

    /// What the update checks found, or the check that the user asked for.
    fn render_update_button(&self, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = Updates::state(cx);
        let (label, tooltip, icon) = match &state {
            UpdateState::Idle => return None,
            UpdateState::Checking => ("Checking for Updates…", None, None),
            UpdateState::UpToDate => ("Lazybird Is Up to Date", None, None),
            UpdateState::Failed(error) => {
                ("Unable to Check for Updates", Some(error.to_string()), None)
            }
            UpdateState::Downloading(release) => (
                "Downloading Update…",
                Some(format!("Downloading Lazybird {}", release.version)),
                None,
            ),
            UpdateState::Available(release) => (
                "Update Available",
                Some(format!(
                    "Lazybird {} is available. Show its downloads.",
                    release.version
                )),
                Some(IconName::Download),
            ),
            UpdateState::Ready(release) => (
                "Restart to Update",
                Some(format!(
                    "Lazybird {} is ready. Restart now to use it.",
                    release.version
                )),
                Some(IconName::RotateCw),
            ),
            UpdateState::OldNightly { days } => (
                "Old Nightly Build",
                Some(format!(
                    "This nightly build is {days} days old and doesn't update itself. Show the latest one."
                )),
                Some(IconName::Download),
            ),
        };
        let actionable = matches!(
            state,
            UpdateState::Available(_) | UpdateState::Ready(_) | UpdateState::OldNightly { .. }
        );
        Some(
            div()
                .id("update")
                .debug_selector(|| "update-button".into())
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .h(px(24.))
                .rounded_full()
                .text_size(px(12.))
                .occlude()
                .when(actionable, |this| {
                    this.bg(theme.accent)
                        .text_color(gpui::white())
                        .hover(|this| this.opacity(0.85))
                })
                .when(!actionable, |this| {
                    this.bg(theme.hover).text_color(theme.muted_text)
                })
                .children(icon.map(|icon| Icon::new(icon).size(px(14.))))
                .child(label)
                .when_some(tooltip, |this, tooltip| {
                    this.tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                    })
                })
                .on_click(cx.listener(move |this, _, window, cx| match &state {
                    UpdateState::Available(release) => {
                        this.open_tab(&release.page, window, cx);
                        cx.defer(Updates::dismiss);
                    }
                    UpdateState::Ready(_) => cx.defer(Updates::restart),
                    UpdateState::OldNightly { .. } => {
                        this.open_tab(NIGHTLY_PAGE, window, cx);
                        cx.defer(Updates::dismiss);
                    }
                    _ => {}
                }))
                .into_any_element(),
        )
    }

    fn show_app_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browser = cx.entity().downgrade();
        let zoom_browser = browser.clone();
        let theme = self.theme;
        let mut entries = vec![
            Entry::item(
                "New Tab",
                on_browser(&browser, |this, window, cx| {
                    this.new_tab(&NewTab, window, cx)
                }),
            )
            .shortcut(NewTab),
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
                "History",
                on_browser(&browser, |this, window, cx| {
                    this.show_history(&ShowHistory, window, cx)
                }),
            )
            .shortcut(ShowHistory),
            Entry::item(
                "Bookmarks",
                on_browser(&browser, |this, window, cx| {
                    this.show_bookmarks(&ShowBookmarks, window, cx)
                }),
            ),
            Entry::item(
                "Downloads",
                on_browser(&browser, |this, window, cx| {
                    this.show_downloads(&ShowDownloads, window, cx)
                }),
            )
            .shortcut(ShowDownloads),
            Entry::item(
                "Lazybird Sync",
                on_browser(&browser, |this, window, cx| {
                    this.show_sync(&ShowSync, window, cx)
                }),
            )
            .trailing(Rc::new(move |_, cx| sync_menu_status(theme, cx))),
            Entry::Separator,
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
            Entry::item(
                "Extensions",
                on_browser(&browser, |this, window, cx| {
                    this.show_extensions(&ShowExtensions, window, cx)
                }),
            ),
        ];
        entries.extend(self.extension_sidebar_menu_entries(cx));
        entries.push(Entry::submenu(
            "Developer",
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
                Entry::item(
                    "Copy System Info",
                    on_browser(&browser, |this, window, cx| {
                        this.copy_system_info(&CopySystemInfo, window, cx)
                    }),
                ),
            ],
        ));
        if Updates::can_check(cx) {
            entries.push(Entry::item(
                "Check for Updates…",
                Rc::new(|_, cx| Updates::check(cx)),
            ));
        }
        entries.push(Entry::item(
            "Report an Issue",
            on_browser(&browser, |this, window, cx| {
                this.report_issue(&ReportIssue, window, cx)
            }),
        ));
        entries.push(
            Entry::item(
                "Settings",
                on_browser(&browser, |this, window, cx| {
                    this.open_settings(&OpenSettings, window, cx)
                }),
            )
            .shortcut(OpenSettings),
        );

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

fn zoom_row(browser: &WeakEntity<Browser>, theme: Theme, cx: &mut App) -> AnyElement {
    let zoom = browser
        .upgrade()
        .and_then(|browser| browser.read(cx).active_tab().map(|tab| tab.zoom));
    let enabled = zoom.is_some();
    let percent = super::location_bar::zoom_percent(zoom.unwrap_or(1.));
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
            .when(enabled, |this| this.hover(|this| this.bg(theme.hover)))
            .when(!enabled, |this| this.opacity(0.5))
            .child(child)
            .on_click(move |_, _, cx| {
                // The menu stays open. So the user can zoom again.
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
        // A click beside the buttons must not close the menu either.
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
