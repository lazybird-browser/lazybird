//! Until the user starts browsing, the first window of a new profile shows the welcome screen in place of the page.
//! Each choice applies at once, so the window around the screen shows it. Until then, the rest of the window takes no
//! input: its actions are not registered, and a layer over the chrome takes the pointer.

use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window, div, hsla,
    linear_color_stop, linear_gradient, prelude::*, px,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    scroll::{Scrollbar, ScrollbarMode},
    switch::Switch,
};

use super::{
    BrowseThemes, Browser, SelectTheme, Tab, TabLayout, page_popups::Entry,
    site_settings::value_button, tabs::on_browser,
};
use crate::{
    engine::{TabSettings, WelcomeSettings},
    hub::Hub,
    theme::{COLOR_THEMES, Theme, color_theme_accent},
};

const DEFAULT_SEARCH_ENGINE: &str = "Kagi";
const DEFAULT_FILTER_LIST: &str = "easyList";
const CONTENT_WIDTH: f32 = 640.;
const WELCOME_TITLE: &str = "Welcome to Lazybird";
/// The opacity of the chrome's controls while they take no input.
const LOCKED_OPACITY: f32 = 0.4;

impl Browser {
    pub(super) fn welcome_settings_changed(
        &mut self,
        settings: WelcomeSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if settings.first_run_complete {
            self.welcome = None;
        } else if self.welcome.is_some() {
            self.welcome = Some(settings);
        } else if !self.privacy.is_private() && Hub::claim_welcome(self.window_id, cx) {
            self.welcome = Some(self.choose_welcome_defaults(settings));
            // The location bar had the keyboard.
            window.focus(&self.welcome_focus, cx);
        }
        cx.notify();
    }

    pub(super) fn shows_welcome(&self) -> bool {
        self.welcome.is_some()
    }

    /// While the welcome screen shows, the active tab is the screen.
    pub(super) fn shown_tab_title(&self, tab: &Tab) -> SharedString {
        if self.shows_welcome() && self.active_tab == Some(tab.id) {
            WELCOME_TITLE.into()
        } else if tab.title.is_empty() {
            tab.url.clone()
        } else {
            tab.title.clone()
        }
    }

    /// The controls of the chrome look disabled while the welcome screen shows.
    pub(super) fn locked_opacity(&self) -> f32 {
        if self.shows_welcome() {
            LOCKED_OPACITY
        } else {
            1.
        }
    }

    /// A layer that takes the pointer from the part of the chrome that it covers, which needs `relative()`. A press on
    /// it still moves the window, as on the toolbar.
    pub(super) fn render_welcome_lock(&self, part: &'static str) -> Option<AnyElement> {
        self.shows_welcome().then(|| {
            div()
                .id(SharedString::from(format!("welcome-lock-{part}")))
                .debug_selector(move || format!("welcome-lock-{part}"))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, super::move_window)
                .into_any_element()
        })
    }

    /// The screen starts with Kagi and its suggestions, and with the content blocker and EasyList on.
    fn choose_welcome_defaults(&self, mut settings: WelcomeSettings) -> WelcomeSettings {
        let Some(engine) = &self.engine else {
            return settings;
        };
        let has_default_engine = settings
            .search_engines
            .iter()
            .any(|search_engine| search_engine.name == DEFAULT_SEARCH_ENGINE);
        if settings.search_engine.is_none() && has_default_engine {
            settings.search_engine = Some(DEFAULT_SEARCH_ENGINE.into());
            settings.search_suggestions = true;
            engine.set_search_engine(settings.search_engine.as_deref(), true);
        }
        if !settings.content_blocking {
            // The content blocker downloads the lists that are on when it starts. So the list goes on first.
            for list in &mut settings.filter_lists {
                if list.identifier == DEFAULT_FILTER_LIST && !list.enabled {
                    list.enabled = true;
                    engine.set_filter_list_enabled(&list.identifier, true);
                }
            }
            settings.content_blocking = true;
            engine.set_content_blocking(true);
        }
        settings
    }

    fn choose_layout(&mut self, layout: TabLayout, cx: &mut Context<Self>) {
        self.change_tab_settings(
            TabSettings {
                vertical_tabs: layout != TabLayout::Horizontal,
                everything_in_sidebar: layout == TabLayout::Sidebar,
                ..self.tab_settings
            },
            cx,
        );
    }

    fn put_sidebar_on_right(&mut self, on_right: bool, cx: &mut Context<Self>) {
        self.change_tab_settings(
            TabSettings {
                vertical_tabs_on_right: on_right,
                ..self.tab_settings
            },
            cx,
        );
    }

    /// The window shows the settings before the engine sends them back.
    fn change_tab_settings(&mut self, settings: TabSettings, cx: &mut Context<Self>) {
        if settings == self.tab_settings {
            return;
        }
        self.tab_settings = settings;
        if let Some(engine) = &self.engine {
            engine.set_tab_settings(settings);
        }
        cx.notify();
    }

    fn choose_color_theme(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.appearance_settings.color_theme = name.into();
        if let Some(engine) = &self.engine {
            engine.set_color_theme(name);
        }
        self.update_theme(window, cx);
    }

    /// The color themes tint only Ladybird's own themes, not Zed's.
    fn shows_ladybird_theme(&self, window: &Window) -> bool {
        let name = self.chosen_theme_name(window);
        self.themes
            .find(&name)
            .is_none_or(|entry| entry.colors.is_none())
    }

    fn show_sidebar_side_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browser = cx.entity().downgrade();
        let on_right = self.tab_settings.vertical_tabs_on_right;
        let entries = [("Left", false), ("Right", true)]
            .into_iter()
            .map(|(label, right)| {
                Entry::item(
                    label,
                    on_browser(&browser, move |this, _, cx| {
                        this.put_sidebar_on_right(right, cx)
                    }),
                )
                .checked(on_right == right)
            })
            .collect();
        self.show_chrome_menu(entries, window, cx);
    }

    fn show_search_engine_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = &self.welcome else {
            return;
        };
        let browser = cx.entity().downgrade();
        let chosen = settings.search_engine.clone();
        let mut entries = vec![
            Entry::item(
                "None",
                on_browser(&browser, |this, _, cx| this.choose_search_engine(None, cx)),
            )
            .checked(chosen.is_none()),
            Entry::Separator,
        ];
        for search_engine in &settings.search_engines {
            let name = search_engine.name.clone();
            let checked = chosen.as_ref() == Some(&name);
            entries.push(
                Entry::item(
                    name.clone(),
                    on_browser(&browser, move |this, _, cx| {
                        this.choose_search_engine(Some(name.clone()), cx)
                    }),
                )
                .checked(checked),
            );
        }
        self.show_chrome_menu(entries, window, cx);
    }

    /// As in Ladybird's own welcome page, choosing a search engine turns its suggestions on.
    fn choose_search_engine(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let suggestions = name.is_some()
            || self
                .welcome
                .as_ref()
                .is_some_and(|settings| settings.search_suggestions);
        self.change_search_settings(name, suggestions, cx);
    }

    fn change_search_settings(
        &mut self,
        name: Option<String>,
        suggestions: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(settings) = &mut self.welcome else {
            return;
        };
        settings.search_engine = name;
        settings.search_suggestions = suggestions;
        if let Some(engine) = &self.engine {
            engine.set_search_engine(settings.search_engine.as_deref(), suggestions);
        }
        cx.notify();
    }

    fn set_content_blocking(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let Some(settings) = &mut self.welcome else {
            return;
        };
        // A content blocker without lists would block nothing.
        if enabled && !settings.filter_lists.iter().any(|list| list.enabled) {
            self.set_filter_list_enabled(DEFAULT_FILTER_LIST, true, cx);
        }
        let Some(settings) = &mut self.welcome else {
            return;
        };
        settings.content_blocking = enabled;
        if let Some(engine) = &self.engine {
            engine.set_content_blocking(enabled);
        }
        cx.notify();
    }

    fn set_filter_list_enabled(&mut self, identifier: &str, enabled: bool, cx: &mut Context<Self>) {
        let Some(list) = self.welcome.as_mut().and_then(|settings| {
            settings
                .filter_lists
                .iter_mut()
                .find(|list| list.identifier == identifier)
        }) else {
            return;
        };
        list.enabled = enabled;
        if let Some(engine) = &self.engine {
            engine.set_filter_list_enabled(identifier, enabled);
        }
        cx.notify();
    }

    fn start_browsing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.welcome = None;
        if let Some(engine) = &self.engine {
            engine.complete_first_run();
        }
        self.focus_page(window, cx);
        cx.notify();
    }

    pub(super) fn render_welcome(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(settings) = &self.welcome else {
            return div().into_any_element();
        };
        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child(WELCOME_TITLE),
            )
            .child(
                div()
                    .text_color(theme.muted_text)
                    .child("You can change any of this later in Settings."),
            );
        let footer = div().flex().justify_end().child(
            Button::new("welcome-start-browsing")
                .debug_selector(|| "welcome-start-browsing".into())
                .label("Start Browsing")
                .primary()
                .on_click(cx.listener(|this, _, window, cx| this.start_browsing(window, cx))),
        );
        let screen = div()
            .id("welcome")
            .debug_selector(|| "welcome".into())
            .track_focus(&self.welcome_focus)
            .track_scroll(&self.welcome_scroll)
            .size_full()
            .overflow_y_scroll()
            .bg(theme.sidebar)
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .max_w(px(CONTENT_WIDTH))
                    .px_6()
                    .py_10()
                    .flex()
                    .flex_col()
                    .gap_8()
                    .child(header)
                    .child(self.render_welcome_layout(theme, cx))
                    .child(self.render_welcome_theme(theme, window, cx))
                    .child(self.render_welcome_search(settings, theme, cx))
                    .child(self.render_welcome_content_blocking(settings, theme, cx))
                    .child(footer),
            );
        div()
            .relative()
            .size_full()
            .child(screen)
            // Unlike the system's default, the bar always shows: it tells the user that there is more below.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(Scrollbar::vertical(&self.welcome_scroll).mode(ScrollbarMode::Always)),
            )
            .into_any_element()
    }

    fn render_welcome_layout(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let layout = self.tab_layout();
        let card = |id: &'static str, choice: TabLayout, label: &'static str| {
            let selected = layout == choice;
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .rounded_lg()
                .border_2()
                .border_color(if selected { theme.accent } else { theme.border })
                .when(selected, |this| this.bg(theme.accent.opacity(0.12)))
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_layout(choice, cx)))
                .child(layout_preview(choice, theme))
                .child(div().px_1().child(label))
        };
        let mut section = section("Layout").child(
            div()
                .flex()
                .gap_3()
                .child(card(
                    "welcome-layout-top",
                    TabLayout::Horizontal,
                    "Tabs on top",
                ))
                .child(card(
                    "welcome-layout-side",
                    TabLayout::Vertical,
                    "Tabs on the side",
                ))
                .child(card(
                    "welcome-layout-sidebar",
                    TabLayout::Sidebar,
                    "Everything in the sidebar",
                )),
        );
        if layout == TabLayout::Vertical {
            let side = if self.tab_settings.vertical_tabs_on_right {
                "Right"
            } else {
                "Left"
            };
            section = section.child(setting_row(
                "Sidebar position",
                None,
                value_button("welcome-sidebar-position", side, theme)
                    .debug_selector(|| "welcome-sidebar-position".into())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show_sidebar_side_menu(window, cx)),
                    ),
                theme,
            ));
        }
        section
    }

    fn render_welcome_theme(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let buttons = div()
            .flex()
            .gap_2()
            .child(
                Button::new("welcome-choose-theme")
                    .debug_selector(|| "welcome-choose-theme".into())
                    .label("Choose Theme\u{2026}")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_theme_picker(&SelectTheme, window, cx)
                    })),
            )
            .child(
                Button::new("welcome-browse-zed-themes")
                    .debug_selector(|| "welcome-browse-zed-themes".into())
                    .label("Browse Zed Themes\u{2026}")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.browse_zed_themes(&BrowseThemes, window, cx)
                    })),
            );
        let mut section = section("Appearance").child(setting_row("Theme", None, buttons, theme));
        if self.shows_ladybird_theme(window) {
            let chosen = self.appearance_settings.color_theme.as_str();
            let chosen = if COLOR_THEMES.contains(&chosen) {
                chosen
            } else {
                "neutral"
            };
            let swatches =
                div().flex().gap_1().children(COLOR_THEMES.map(|name| {
                    swatch(name, name == chosen, theme).on_click(cx.listener(
                        move |this, _, window, cx| this.choose_color_theme(name, window, cx),
                    ))
                }));
            section = section.child(setting_row(
                "Accent color",
                Some("The colors of tabs, toolbars, menus and highlights.".into()),
                swatches,
                theme,
            ));
        }
        section
    }

    fn render_welcome_search(
        &self,
        settings: &WelcomeSettings,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let chosen = settings.search_engine.clone();
        let mut section = section("Search").child(setting_row(
            "Search engine",
            None,
            value_button(
                "welcome-search-engine",
                chosen.clone().unwrap_or_else(|| "None".into()),
                theme,
            )
            .debug_selector(|| "welcome-search-engine".into())
            .on_click(cx.listener(|this, _, window, cx| this.show_search_engine_menu(window, cx))),
            theme,
        ));
        let suggests = settings
            .search_engines
            .iter()
            .find(|search_engine| Some(&search_engine.name) == chosen.as_ref())
            .filter(|search_engine| search_engine.has_suggestions);
        if let Some(search_engine) = suggests {
            let name = search_engine.name.clone();
            section = section.child(setting_row(
                "Show search suggestions",
                Some(format!("Sends what you type to {name}.").into()),
                div()
                    .debug_selector(|| "welcome-search-suggestions".into())
                    .child(
                        Switch::new("welcome-search-suggestions")
                            .checked(settings.search_suggestions)
                            .accessibility_label("Show search suggestions")
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                this.change_search_settings(Some(name.clone()), *checked, cx)
                            })),
                    ),
                theme,
            ));
        }
        section
    }

    fn render_welcome_content_blocking(
        &self,
        settings: &WelcomeSettings,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut section = section("Content blocking").child(setting_row(
            "Block ads, trackers and more",
            Some("If a site breaks, turn it off for that site in its settings.".into()),
            div()
                .debug_selector(|| "welcome-content-blocking".into())
                .child(
                    Switch::new("welcome-content-blocking")
                        .checked(settings.content_blocking)
                        .accessibility_label("Block ads, trackers and more")
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_content_blocking(*checked, cx)
                        })),
                ),
            theme,
        ));
        if settings.content_blocking && !settings.filter_lists.is_empty() {
            let rows =
                settings
                    .filter_lists
                    .iter()
                    .enumerate()
                    .map(|(index, list)| {
                        let selector = format!("welcome-filter-list-{}", list.identifier);
                        let identifier = list.identifier.clone();
                        div()
                            .flex()
                            .items_start()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .when(index > 0, |this| {
                                this.border_t_1().border_color(theme.border)
                            })
                            .child(
                                div().pt_0p5().debug_selector(move || selector).child(
                                    Checkbox::new(SharedString::from(format!(
                                        "welcome-filter-list-{}",
                                        list.identifier
                                    )))
                                    .checked(list.enabled)
                                    .accessibility_label(list.name.clone())
                                    .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                        this.set_filter_list_enabled(&identifier, *checked, cx)
                                    })),
                                ),
                            )
                            .child(
                                div().flex().flex_col().child(list.name.clone()).child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_text)
                                        .child(list.description.clone()),
                                ),
                            )
                    });
            section = section.child(
                div()
                    .flex()
                    .flex_col()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.chrome)
                    .children(rows),
            );
        }
        section
    }
}

fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap_3().child(
        div()
            .text_size(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    )
}

fn setting_row(
    title: &'static str,
    description: Option<SharedString>,
    control: impl IntoElement,
    theme: Theme,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(title)
                .children(description.map(|description| {
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_text)
                        .child(description)
                })),
        )
        .child(div().flex_none().child(control))
}

/// A small picture of the window in the layout, as in Ladybird's settings.
fn layout_preview(layout: TabLayout, theme: Theme) -> Div {
    let line = theme.muted_text.opacity(0.3);
    let pill = |width: f32| div().w(px(width)).h(px(5.)).rounded_full().bg(line);
    let location_bar = || {
        div()
            .h(px(16.))
            .px_2()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_1().h(px(5.)).rounded_full().bg(line))
    };
    let sidebar = |holds_toolbar: bool| {
        div()
            .w(px(36.))
            .h_full()
            .p_1p5()
            .flex()
            .flex_col()
            .gap_1()
            .bg(theme.hover)
            .when(holds_toolbar, |this| {
                this.child(div().w_full().h(px(8.)).mb_1().rounded_sm().bg(line))
            })
            .child(pill(24.))
            .child(pill(24.).bg(theme.muted_text.opacity(0.5)))
            .child(pill(24.))
    };
    let window = div()
        .h(px(72.))
        .flex()
        .overflow_hidden()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.sidebar);
    match layout {
        TabLayout::Horizontal => window
            .flex_col()
            .child(
                div()
                    .h(px(14.))
                    .px_2()
                    .flex()
                    .items_end()
                    .gap_1()
                    .bg(theme.hover)
                    .child(div().w(px(22.)).h(px(10.)).rounded_t_sm().bg(theme.sidebar))
                    .child(pill(16.).mb_0p5())
                    .child(pill(16.).mb_0p5()),
            )
            .child(location_bar()),
        TabLayout::Vertical => window
            .child(sidebar(false))
            .child(div().flex_1().child(location_bar())),
        TabLayout::Sidebar => window.child(sidebar(true)),
    }
}

fn swatch(name: &'static str, chosen: bool, theme: Theme) -> Stateful<Div> {
    let selector = format!("welcome-accent-{name}");
    let color = div().size_full().rounded_full();
    let color = match color_theme_accent(name) {
        Some(accent) => color.bg(accent),
        // "neutral" follows the system's accent color, so it shows every color.
        None => color
            .relative()
            .bg(linear_gradient(
                45.,
                linear_color_stop(hsla(0.95, 0.75, 0.55, 1.), 0.),
                linear_color_stop(hsla(0.6, 0.75, 0.55, 1.), 1.),
            ))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded_full()
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(hsla(0.14, 0.9, 0.55, 0.9), 0.),
                        linear_color_stop(hsla(0.35, 0.7, 0.5, 0.), 1.),
                    )),
            ),
    };
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .size(px(28.))
        .p(px(2.))
        .rounded_full()
        .border_2()
        .border_color(if chosen {
            theme.text.opacity(0.6)
        } else {
            gpui::transparent_black()
        })
        .cursor_pointer()
        .child(color)
}
