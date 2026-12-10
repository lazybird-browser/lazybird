//! The new tab page, which GPUI draws in place of Ladybird's about:newtab: a gradient in the theme's colors with a glow
//! that follows the pointer, the time, and the sites the user visits most, which come in one after another.

use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    Animation, AnimationExt as _, AnyElement, Bounds, BoxShadow, Context, Image, ImageFormat,
    MouseMoveEvent, Pixels, Point, SharedString, Task, Window, canvas, div, ease_out_quint, img,
    linear_color_stop, linear_gradient, point, prelude::*, px,
};

use super::{Browser, page_popups::Entry, tabs::on_browser};
use crate::{engine::HistoryPage, theme::Theme};

/// How many sites the page offers.
const TOP_SITE_COUNT: usize = 8;
const GLOW_SIZE: f32 = 8.;

pub(super) struct TopSite {
    url: SharedString,
    title: SharedString,
    favicon: Option<Arc<Image>>,
}

#[derive(Default)]
pub(super) struct NewTabPage {
    top_sites: Vec<TopSite>,
    /// Where the pointer is over the page, in the page's own coordinates.
    pointer: Option<Point<Pixels>>,
    /// Where the page is in the window, as last painted.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Counts the times the page was shown, which starts its tiles' entrance over.
    shown: usize,
    _clock: Option<Task<()>>,
}

impl Browser {
    pub(super) fn active_tab_shows_new_tab_page(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| is_new_tab_page(&tab.url))
    }

    /// Readies the new tab page as it is shown: asks for the sites to offer and starts the clock.
    pub(super) fn new_tab_page_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(engine) = &self.engine {
            engine.query_top_sites(TOP_SITE_COUNT);
        }
        self.new_tab_page.shown += 1;
        self.new_tab_page._clock = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                let shown = this
                    .update(cx, |this, cx| {
                        let shown = this.active_tab_shows_new_tab_page();
                        if shown {
                            cx.notify();
                        }
                        shown
                    })
                    .unwrap_or(false);
                if !shown {
                    break;
                }
            }
        }));
    }

    pub(super) fn set_top_sites(&mut self, pages: Vec<HistoryPage>, cx: &mut Context<Self>) {
        self.new_tab_page.top_sites = pages
            .into_iter()
            .map(|page| TopSite {
                // A site is named by its host, which a page's title, such as that of a search, often is not.
                title: host_of(&page.url).into(),
                url: page.url.into(),
                favicon: page
                    .favicon_png
                    .map(|png| Arc::new(Image::from_bytes(ImageFormat::PNG, png))),
            })
            .collect();
        cx.notify();
    }

    pub(super) fn render_new_tab_page(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.new_tab_page;
        let now = jiff::ZonedDateTime::now();
        let greeting = match now.hour() {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            18..=23 => "Good evening",
            _ => "Up late",
        };
        let (hour, minute) = (now.hour(), now.minute());
        let time = format!(
            "{}:{minute:02}",
            if hour % 12 == 0 { 12 } else { hour % 12 }
        );
        let date = now.strftime("%A, %B %-d").to_string();

        // The theme's accent, as a wash from one corner, and a deeper one from the other.
        let (start, end) = if theme.is_dark {
            (
                theme.accent.opacity(0.32),
                theme.sidebar.blend(theme.accent.opacity(0.08)),
            )
        } else {
            (theme.accent.opacity(0.22), theme.chrome)
        };
        let bounds = page.bounds.clone();
        let glow = page.pointer.map(|pointer| {
            div()
                .absolute()
                .left(pointer.x - px(GLOW_SIZE / 2.))
                .top(pointer.y - px(GLOW_SIZE / 2.))
                .size(px(GLOW_SIZE))
                .rounded_full()
                .shadow(vec![BoxShadow {
                    color: theme
                        .accent
                        .opacity(if theme.is_dark { 0.28 } else { 0.22 }),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(220.),
                    spread_radius: px(140.),
                    inset: false,
                }])
        });

        let shown = page.shown;
        let tiles = page.top_sites.iter().enumerate().map(|(index, site)| {
            let url = site.url.clone();
            let initial: SharedString = site
                .title
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "\u{2022}".into())
                .into();
            div()
                .id(("top-site", index))
                .w(px(112.))
                .p_3()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .rounded_xl()
                .cursor_pointer()
                .hover(|this| this.bg(theme.text.opacity(0.06)))
                .child(
                    div()
                        .size(px(52.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_2xl()
                        .bg(theme.surface.opacity(0.85))
                        .border_1()
                        .border_color(theme.border.opacity(0.6))
                        .shadow_md()
                        .child(match site.favicon.clone() {
                            Some(favicon) => img(favicon).size(px(26.)).into_any_element(),
                            None => div()
                                .text_size(px(20.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.accent)
                                .child(initial)
                                .into_any_element(),
                        }),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(px(12.))
                        .text_color(theme.text)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(site.title.clone()),
                )
                .on_click(
                    cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        match (&this.engine, this.active_tab) {
                            (Some(engine), Some(tab)) if !event.modifiers().platform => {
                                engine.load(tab, &url);
                                window.focus(&this.page_focus, cx);
                            }
                            _ => this.open_tab(&url, window, cx),
                        }
                    }),
                )
                // The tiles rise into place one after another.
                .with_animation(
                    ("top-site-entrance", shown * 100 + index),
                    Animation::new(Duration::from_millis(420 + index as u64 * 45))
                        .with_easing(ease_out_quint()),
                    |tile, delta| tile.opacity(delta).mt(px((1. - delta) * 16.)),
                )
        });

        div()
            .id("new-tab-page")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(linear_gradient(
                135.,
                linear_color_stop(start, 0.),
                linear_color_stop(end, 0.75),
            ))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let origin = bounds.get().origin;
                this.new_tab_page.pointer = Some(event.position - origin);
                cx.notify();
            }))
            .child(
                canvas(
                    {
                        let bounds = page.bounds.clone();
                        move |area, _, _| bounds.set(area)
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(glow)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_6()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(72.))
                                    .font_weight(gpui::FontWeight::LIGHT)
                                    .text_color(theme.text)
                                    .child(time),
                            )
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .text_color(theme.muted_text)
                                    .child(format!("{greeting} \u{00b7} {date}")),
                            ),
                    )
                    .when(
                        !page.top_sites.is_empty() && !self.ui_state.borrow().hide_top_sites,
                        |this| {
                            this.child(
                                div()
                                    .max_w(px(4. * 112. + 3. * 8.))
                                    .flex()
                                    .flex_wrap()
                                    .justify_center()
                                    .gap_2()
                                    .children(tiles),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .id("new-tab-page-settings")
                    .absolute()
                    .right_3()
                    .bottom_3()
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(theme.muted_text)
                    .hover(|this| this.bg(theme.text.opacity(0.08)).text_color(theme.text))
                    .child(
                        gpui_component::Icon::new(gpui_kit_assets::IconName::Settings)
                            .size(px(16.)),
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show_new_tab_page_menu(window, cx)),
                    ),
            )
            .into_any_element()
    }

    fn show_new_tab_page_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browser = cx.entity().downgrade();
        let shows_top_sites = !self.ui_state.borrow().hide_top_sites;
        let entries = vec![
            Entry::item(
                "Show Most Visited Sites",
                on_browser(&browser, move |this, _, cx| {
                    this.ui_state.borrow_mut().hide_top_sites = shows_top_sites;
                    this.save_ui_state(cx);
                    cx.notify();
                }),
            )
            .checked(shows_top_sites),
            Entry::Separator,
            Entry::item(
                "Change Theme\u{2026}",
                on_browser(&browser, |this, window, cx| {
                    this.toggle_theme_picker(&super::SelectTheme, window, cx)
                }),
            )
            .shortcut(super::SelectTheme),
        ];
        self.show_chrome_menu(entries, window, cx);
    }
}

/// Whether the page is the new tab page, which GPUI draws in its place.
pub(super) fn is_new_tab_page(url: &str) -> bool {
    url.is_empty() || url == "about:newtab"
}

fn host_of(url: &str) -> String {
    url.split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .unwrap_or(url)
        .trim_start_matches("www.")
        .to_owned()
}
