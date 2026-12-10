//! The settings of the site that the active tab's page is from, in a panel that hangs from the button at the start of
//! the location bar, as in Ladybird's own UI: the permissions the user decided, autoplay, dark mode and content
//! blocking, with what content blocking kept the page from loading.

use gpui::{
    AnyElement, Context, FocusHandle, KeyDownEvent, MouseButton, SharedString, Window, anchored,
    deferred, div, img, point, prelude::*, px,
};
use gpui_component::{Disableable as _, Icon, switch::Switch};
use gpui_kit_assets::IconName;

use super::{Browser, page_popups::Entry, tabs::on_browser};
use crate::{
    engine::{AutoplayPolicy, Permission, PermissionDecision, SiteSettings, TabId},
    theme::Theme,
};

const PANEL_WIDTH: f32 = 344.;
const ROW_HEIGHT: f32 = 36.;

/// The panel, while it shows.
pub(super) struct SiteSettingsPanel {
    tab: TabId,
    /// The settings, once the engine sent them: none for a page that is not from a website.
    settings: Option<Option<SiteSettings>>,
    /// Whether the panel shows what was blocked on the page, in place of the site.
    shows_blocked: bool,
    /// The panel takes the keyboard, for Escape to close it.
    focus: FocusHandle,
}

fn permission_label(permission: Permission) -> &'static str {
    match permission {
        Permission::Camera => "Camera",
        Permission::Geolocation => "Location",
        Permission::Microphone => "Microphone",
        Permission::Notifications => "Notifications",
    }
}

fn permission_icon(permission: Permission) -> IconName {
    match permission {
        Permission::Camera => IconName::Camera,
        Permission::Geolocation => IconName::MapPin,
        Permission::Microphone => IconName::Mic,
        Permission::Notifications => IconName::Bell,
    }
}

fn decision_label(decision: Option<PermissionDecision>) -> &'static str {
    match decision {
        Some(PermissionDecision::Allow) => "Allow",
        Some(PermissionDecision::AllowOnce) => "Allow this time",
        Some(PermissionDecision::Block) => "Block",
        None => "Ask",
    }
}

impl SiteSettingsPanel {
    pub(super) fn tab(&self) -> TabId {
        self.tab
    }

    pub(super) fn settings(&self) -> Option<Option<&SiteSettings>> {
        self.settings.as_ref().map(Option::as_ref)
    }
}

impl Browser {
    /// Shows the settings of the active tab's site, or hides them when they show.
    pub(super) fn toggle_site_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.site_settings.is_some() {
            self.close_site_settings(cx);
            return;
        }
        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) else {
            return;
        };
        engine.watch_site_settings(tab, true);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.site_settings = Some(SiteSettingsPanel {
            tab,
            settings: None,
            shows_blocked: false,
            focus,
        });
        cx.notify();
    }

    pub(super) fn close_site_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = self.site_settings.take() {
            if let Some(engine) = &self.engine {
                engine.watch_site_settings(panel.tab, false);
            }
            cx.notify();
        }
    }

    pub(super) fn site_settings_changed(
        &mut self,
        tab: TabId,
        settings: Option<SiteSettings>,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.site_settings.as_mut().filter(|panel| panel.tab == tab) else {
            return;
        };
        // What was blocked shows only while content blocking is on.
        if !settings
            .as_ref()
            .is_some_and(|settings| settings.content_blocking)
        {
            panel.shows_blocked = false;
        }
        panel.settings = Some(settings);
        cx.notify();
    }

    /// The tab whose settings the panel shows, and the settings, once they came.
    fn shown_site_settings(&self) -> Option<(TabId, &SiteSettings)> {
        let panel = self.site_settings.as_ref()?;
        Some((panel.tab, panel.settings.as_ref()?.as_ref()?))
    }

    pub(super) fn show_autoplay_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, settings)) = self.shown_site_settings() else {
            return;
        };
        let browser = cx.entity().downgrade();
        let site_choice = settings
            .autoplay_is_site_choice
            .then_some(settings.autoplay);
        let mut entries: Vec<Entry> = AutoplayPolicy::ALL
            .into_iter()
            .map(|policy| {
                Entry::item(
                    policy.label(),
                    on_browser(&browser, move |this, _, _| {
                        if let Some(engine) = &this.engine {
                            engine.set_site_autoplay(tab, Some(policy));
                        }
                    }),
                )
                .checked(site_choice == Some(policy))
            })
            .collect();
        entries.push(
            Entry::item(
                format!("Default ({})", settings.default_autoplay.label()),
                on_browser(&browser, move |this, _, _| {
                    if let Some(engine) = &this.engine {
                        engine.set_site_autoplay(tab, None);
                    }
                }),
            )
            .checked(site_choice.is_none()),
        );
        self.show_chrome_menu(entries, window, cx);
    }

    fn show_permission_menu(
        &mut self,
        permission: Permission,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((tab, settings)) = self.shown_site_settings() else {
            return;
        };
        let Some(row) = settings
            .permissions
            .iter()
            .find(|row| row.permission == permission)
        else {
            return;
        };
        let browser = cx.entity().downgrade();
        let decision = row.decision;
        let mut choices = vec![Some(PermissionDecision::Allow)];
        // A one-time grant can be kept while it lasts, but not given from here.
        if row.one_time_grant_is_live {
            choices.push(Some(PermissionDecision::AllowOnce));
        }
        choices.extend([None, Some(PermissionDecision::Block)]);
        let entries = choices
            .into_iter()
            .map(|choice| {
                Entry::item(
                    decision_label(choice),
                    on_browser(&browser, move |this, _, _| {
                        if let Some(engine) = &this.engine {
                            engine.set_site_permission(tab, permission, choice);
                        }
                    }),
                )
                .checked(choice == decision)
            })
            .collect();
        self.show_chrome_menu(entries, window, cx);
    }

    /// Opens a page of Ladybird's settings in a new tab, and closes the panel.
    fn open_settings_page(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_site_settings(cx);
        self.open_tab(url, window, cx);
    }

    pub(super) fn render_site_settings(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel = self.site_settings.as_ref()?;
        let settings = panel.settings.as_ref()?;
        let tab = self.tabs.iter().find(|tab| tab.id == panel.tab)?;
        let favicon = tab.favicon.clone();
        let button = self.location_bar.read(cx).site_settings_button_bounds();

        let content: Vec<AnyElement> = match settings {
            None => self.render_page_without_site(&tab.title, favicon, theme, cx),
            Some(settings) if panel.shows_blocked => self.render_blocked(settings, theme, cx),
            Some(settings) => self.render_site(panel.tab, settings, favicon, theme, cx),
        };

        let card = div()
            .id("site-settings-panel")
            .debug_selector(|| "site-settings-panel".into())
            .track_focus(&panel.focus)
            .key_context("SiteSettings")
            .occlude()
            .w(px(PANEL_WIDTH))
            .px_1p5()
            .py_2()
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
            // NB: A menu that the panel opened takes the press that picks from it, which leaves the panel open.
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if !this.page_popup_is_open() {
                    this.close_site_settings(cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_site_settings(cx);
                    this.focus_page(window, cx);
                    cx.stop_propagation();
                }
            }))
            .children(content);

        Some(
            deferred(
                anchored()
                    .position(point(button.left() - px(4.), button.bottom() + px(10.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    fn render_site(
        &self,
        tab: TabId,
        settings: &SiteSettings,
        favicon: Option<std::sync::Arc<gpui::RenderImage>>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = vec![heading(
            favicon,
            settings.host.clone().into(),
            settings
                .insecure
                .then(|| SharedString::from("Connection is not secure")),
            theme,
        )];
        rows.push(separator(theme));

        for (index, row) in settings.permissions.iter().enumerate() {
            let permission = row.permission;
            rows.push(setting_row(
                permission_icon(permission),
                permission_label(permission),
                value_button(
                    ("site-settings-permission", index),
                    decision_label(row.decision),
                    theme,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_permission_menu(permission, window, cx)
                }))
                .into_any_element(),
                theme,
            ));
        }
        rows.push(setting_row(
            IconName::Volume2,
            "Autoplay",
            value_button("site-settings-autoplay", settings.autoplay.label(), theme)
                .debug_selector(|| "site-settings-autoplay".into())
                .on_click(cx.listener(|this, _, window, cx| this.show_autoplay_menu(window, cx)))
                .into_any_element(),
            theme,
        ));
        rows.push(separator(theme));

        rows.push(setting_row(
            IconName::Moon,
            "Force dark mode",
            div()
                .debug_selector(|| "site-settings-force-dark".into())
                .child(
                    Switch::new("site-settings-force-dark")
                        .checked(settings.force_dark)
                        .disabled(!settings.can_force_dark)
                        .accessibility_label("Force dark mode on this site")
                        .on_click(cx.listener(move |this, checked: &bool, _, _| {
                            if let Some(engine) = &this.engine {
                                engine.set_site_force_dark(tab, *checked);
                            }
                        })),
                )
                .into_any_element(),
            theme,
        ));
        rows.push(setting_row(
            IconName::Shield,
            "Content blocking",
            div()
                .debug_selector(|| "site-settings-content-blocking".into())
                .child(
                    Switch::new("site-settings-content-blocking")
                        .checked(settings.content_blocking)
                        .disabled(!settings.can_toggle_content_blocking)
                        .accessibility_label("Content blocking on this site")
                        .on_click(cx.listener(move |this, checked: &bool, _, _| {
                            if let Some(engine) = &this.engine {
                                engine.set_site_content_blocking(tab, *checked);
                            }
                        })),
                )
                .into_any_element(),
            theme,
        ));
        if settings.content_blocking {
            rows.push(
                div()
                    .id("site-settings-blocked")
                    .debug_selector(|| "site-settings-blocked".into())
                    .h(px(ROW_HEIGHT))
                    .px_2p5()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover))
                    // NB: The space stands in for the icons of the rows above.
                    .child(div().w(px(16.)).flex_none())
                    .child(div().flex_1().child("Blocked on this page"))
                    .child(
                        div()
                            .text_color(theme.muted_text)
                            .child(settings.blocked_resources.len().to_string()),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(px(12.))
                            .text_color(theme.muted_text),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(panel) = &mut this.site_settings {
                            panel.shows_blocked = true;
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
        }
        rows.push(separator(theme));

        let can_reset = settings.can_reset;
        rows.push(
            div()
                .flex()
                .justify_between()
                .px_1()
                .child(
                    link("site-settings-reset", "Reset permissions", can_reset, theme).on_click(
                        cx.listener(move |this, _, _, _| {
                            if let Some(engine) = &this.engine {
                                engine.reset_site_settings(tab);
                            }
                        }),
                    ),
                )
                .child(
                    link("site-settings-all", "All site settings", true, theme).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.open_settings_page("about:settings#permissions", window, cx)
                        }),
                    ),
                )
                .into_any_element(),
        );
        rows
    }

    fn render_blocked(
        &self,
        settings: &SiteSettings,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let count = settings.blocked_resources.len();
        let mut rows = vec![
            div()
                .flex()
                .items_center()
                .gap_1()
                .pl_1()
                .pr_2p5()
                .child(
                    div()
                        .id("site-settings-back")
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.hover))
                        .child(Icon::new(IconName::ChevronLeft).size(px(14.)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(panel) = &mut this.site_settings {
                                panel.shows_blocked = false;
                                cx.notify();
                            }
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Blocked on this page"),
                )
                .child(div().text_color(theme.muted_text).child(count.to_string()))
                .into_any_element(),
            separator(theme),
        ];
        let list = div()
            .id("site-settings-blocked-list")
            .debug_selector(|| "site-settings-blocked-list".into())
            .max_h(px(320.))
            .overflow_y_scroll()
            .px_2p5()
            .flex()
            .flex_col();
        let list = if settings.blocked_resources.is_empty() {
            list.child(
                div()
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .text_color(theme.muted_text)
                    .child("Nothing has been blocked on this page."),
            )
        } else {
            list.children(settings.blocked_resources.iter().map(|resource| {
                div()
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(resource.host.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(theme.muted_text)
                            .child(resource.kind.clone()),
                    )
            }))
        };
        rows.push(list.into_any_element());
        rows.push(separator(theme));
        rows.push(
            div()
                .flex()
                .justify_end()
                .px_1()
                .child(
                    link("site-settings-filter-lists", "Filter lists", true, theme).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.open_settings_page("about:settings#blocking", window, cx)
                        }),
                    ),
                )
                .into_any_element(),
        );
        rows
    }

    fn render_page_without_site(
        &self,
        title: &str,
        favicon: Option<std::sync::Arc<gpui::RenderImage>>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let title: SharedString = if title.is_empty() {
            "This page".into()
        } else {
            title.to_owned().into()
        };
        vec![
            heading(
                favicon,
                title,
                Some("This page isn't from a website, so it has no site settings.".into()),
                theme,
            ),
            separator(theme),
            div()
                .flex()
                .justify_end()
                .px_1()
                .child(
                    link("site-settings-all", "All site settings", true, theme).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.open_settings_page("about:settings#permissions", window, cx)
                        }),
                    ),
                )
                .into_any_element(),
        ]
    }
}

/// The site's favicon, or a globe, its name, and what to know about it.
fn heading(
    favicon: Option<std::sync::Arc<gpui::RenderImage>>,
    title: SharedString,
    detail: Option<SharedString>,
    theme: Theme,
) -> AnyElement {
    div()
        .px_2p5()
        .pt_1p5()
        .flex()
        .items_center()
        .gap_2p5()
        .child(
            div()
                .size(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .bg(theme.hover)
                .child(match favicon {
                    Some(favicon) => img(favicon).size(px(16.)).into_any_element(),
                    None => Icon::new(IconName::Globe)
                        .size(px(16.))
                        .text_color(theme.muted_text)
                        .into_any_element(),
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .debug_selector(|| "site-settings-host".into())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(title),
                )
                .children(detail.map(|detail| {
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_text)
                        .whitespace_normal()
                        .child(detail)
                })),
        )
        .into_any_element()
}

fn separator(theme: Theme) -> AnyElement {
    div()
        .mx_2p5()
        .my_1p5()
        .h(px(1.))
        .bg(theme.border)
        .into_any_element()
}

/// A row with an icon and a label, and the control that sets it.
fn setting_row(
    icon: IconName,
    label: &'static str,
    control: AnyElement,
    theme: Theme,
) -> AnyElement {
    div()
        .h(px(ROW_HEIGHT))
        .px_2p5()
        .flex()
        .items_center()
        .gap_2p5()
        .child(Icon::new(icon).size(px(16.)).text_color(theme.text))
        .child(div().flex_1().child(label))
        .child(control)
        .into_any_element()
}

/// A button that shows a setting's value, and opens the menu of its other values.
fn value_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(24.))
        .px_2()
        .flex()
        .items_center()
        .gap_1()
        .rounded_md()
        .bg(theme.hover)
        .cursor_pointer()
        .hover(|this| this.bg(theme.selection))
        .child(label)
        .child(
            Icon::new(IconName::ChevronDown)
                .size(px(12.))
                .text_color(theme.muted_text),
        )
}

fn link(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .px_1p5()
        .py_1()
        .rounded_md()
        .text_color(if enabled {
            theme.accent
        } else {
            theme.muted_text
        })
        .when(enabled, |this| {
            this.cursor_pointer().hover(|this| this.bg(theme.hover))
        })
        .when(!enabled, |this| this.opacity(0.6).occlude())
        .child(label)
}
