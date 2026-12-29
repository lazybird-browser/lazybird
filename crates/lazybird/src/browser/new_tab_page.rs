//! GPUI draws the new tab page in place of Ladybird's about:newtab. The user sets the opacity of the page's background.
//! Where the background is not opaque, the window shows what is behind it, blurred.

use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, BoxShadow, ColorSpace, Context, Entity,
    Image, ImageFormat, MouseMoveEvent, Pixels, Point, SharedString, Subscription, Task, Window,
    canvas, div, ease_out_quint, img, linear_color_stop, linear_gradient, point, prelude::*, px,
};
use gpui_component::slider::{Slider, SliderEvent, SliderState};

use super::{Browser, EngineState, page_popups::Entry, tabs::on_browser};
use crate::{engine::HistoryPage, hub::Hub, theme::Theme};

const TOP_SITE_COUNT: usize = 8;
const GLOW_SIZE: f32 = 8.;

pub(super) struct TopSite {
    url: SharedString,
    title: SharedString,
    pub(super) favicon: Option<Arc<Image>>,
}

#[derive(Default)]
pub(super) struct NewTabPage {
    pub(super) top_sites: Vec<TopSite>,
    /// The pointer position, relative to the page's origin.
    pointer: Option<Point<Pixels>>,
    /// The page's bounds in the window at the last paint.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The number of times the page was shown. A new number starts the entrance animation of the tiles again.
    shown: usize,
    _clock: Option<Task<()>>,

    _opacity_slider: Option<Subscription>,
}

impl Browser {
    /// The page that the engine opens in a new tab of this window.
    pub(super) fn new_tab_url(&self, cx: &App) -> SharedString {
        self.custom_new_tab_page(cx)
            .unwrap_or_else(|| NEW_TAB_PAGE_URL.into())
    }

    /// The location bar leaves out the address of a custom new tab page, as it does that of the new tab page.
    pub(super) fn show_active_tab_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let custom_new_tab_page = self.custom_new_tab_page(cx);
        let (url, address) = self
            .active_tab()
            .filter(|tab| custom_new_tab_page.as_ref() != Some(&tab.url))
            .map(|tab| (tab.url.clone(), tab.address.clone()))
            .unwrap_or_default();
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_url(&url, address, window, cx)
        });
    }

    fn custom_new_tab_page(&self, cx: &App) -> Option<SharedString> {
        if self.privacy.is_private() {
            return None;
        }
        Hub::global(cx).custom_new_tab_page()
    }

    /// The page of an extension can change the fragment of its address, as a page with views of its own does.
    pub(super) fn active_tab_shows_custom_new_tab_page(&self, cx: &App) -> bool {
        self.active_tab()
            .zip(self.custom_new_tab_page(cx))
            .is_some_and(|(tab, page)| without_fragment(&tab.url) == without_fragment(&page))
    }

    pub(super) fn active_tab_shows_new_tab_page(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| is_new_tab_page(&tab.url))
    }

    pub(super) fn shows_frosted_new_tab_page(&self) -> bool {
        matches!(self.engine_state, EngineState::Running)
            && self.engine.is_some()
            && self.split.is_none()
            && !self.shows_welcome()
            && self.active_tab_shows_new_tab_page()
            && self.ui_state.borrow().new_tab_page_opacity() < 1.
    }

    pub(super) fn new_tab_page_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query_top_sites();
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

    fn query_top_sites(&self) {
        // The engine does not know the removed sites. So it sends enough sites to fill their places.
        let removed = self.ui_state.borrow().removed_top_sites.len();
        if let Some(engine) = &self.engine {
            engine.query_top_sites(TOP_SITE_COUNT + removed);
        }
    }

    pub(super) fn set_top_sites(&mut self, pages: Vec<HistoryPage>, cx: &mut Context<Self>) {
        let removed = self.ui_state.borrow().removed_top_sites.clone();
        self.new_tab_page.top_sites = pages
            .into_iter()
            .filter(|page| !is_removed(&page.site_key, &removed))
            .take(TOP_SITE_COUNT)
            .map(|page| TopSite {
                // A page's title is often not the name of the site, for example the title of a search. So name the
                // site by its host.
                title: page.site_key.into(),
                url: page.url.into(),
                favicon: page.favicon_png.map(|png| {
                    let png = crate::favicon::shrink_favicon_png(
                        png,
                        crate::favicon::NEW_TAB_PAGE_FAVICON,
                    );
                    Arc::new(Image::from_bytes(ImageFormat::PNG, png))
                }),
            })
            .collect();
        cx.notify();
    }

    pub(super) fn render_new_tab_page(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.new_tab_page;
        let now = jiff::ZonedDateTime::now();
        let (hour, minute) = (now.hour(), now.minute());
        let time = format!(
            "{}:{minute:02}",
            if hour % 12 == 0 { 12 } else { hour % 12 }
        );
        let date = now.strftime("%A, %B %-d").to_string();

        let opacity = self.ui_state.borrow().new_tab_page_opacity();
        // The far corner ends on the chrome's color. The darker color of the sidebar looks like a shadow there.
        let (start, end) = if theme.is_dark {
            (
                theme.accent.opacity(0.32),
                theme.chrome.blend(theme.accent.opacity(0.16)),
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
                .debug_selector(move || format!("top-site-{index}"))
                .group("top-site")
                .relative()
                .w(px(112.))
                .p_3()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .rounded_xl()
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
                .child(
                    div()
                        .id(("remove-top-site", index))
                        .debug_selector(move || format!("remove-top-site-{index}"))
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_color(theme.muted_text)
                        .invisible()
                        .group_hover("top-site", |this| this.visible())
                        .hover(|this| this.bg(theme.text.opacity(0.1)).text_color(theme.text))
                        .child(
                            gpui_component::Icon::new(gpui_kit_assets::IconName::X).size(px(12.)),
                        )
                        .tooltip(|window, cx| {
                            gpui_component::tooltip::Tooltip::new("Remove").build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // The tile under the button would open the site.
                            cx.stop_propagation();
                            this.remove_top_site(index, cx);
                        })),
                )
                .on_click(
                    cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        match (&this.engine, this.active_tab) {
                            (Some(engine), Some(tab)) if !event.modifiers().secondary(cx) => {
                                engine.load(tab, &url);
                                window.focus(&this.page_focus, cx);
                            }
                            _ => this.open_tab(&url, window, cx),
                        }
                    }),
                )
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
            // The window paints no background while the page shows the blur through. So the page paints the window's
            // background under its gradient.
            .bg(theme.chrome.opacity(opacity))
            // The gradient must run from corner to corner. If it ends before a corner, the eye sees a dark line where
            // its slope stops.
            .child(
                div().absolute().size_full().bg(linear_gradient(
                    135.,
                    linear_color_stop(start.opacity(opacity), 0.),
                    linear_color_stop(end.opacity(opacity), 1.),
                )
                .color_space(ColorSpace::Oklab)),
            )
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
                                    .debug_selector(|| "new-tab-page-date".into())
                                    .text_size(px(17.))
                                    .text_color(theme.muted_text)
                                    .child(date),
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
                    .debug_selector(|| "new-tab-page-settings".into())
                    .absolute()
                    .right_3()
                    .bottom_3()
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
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
        let (shows_top_sites, has_removed_sites, opacity) = {
            let ui_state = self.ui_state.borrow();
            (
                !ui_state.hide_top_sites,
                !ui_state.removed_top_sites.is_empty(),
                ui_state.new_tab_page_opacity(),
            )
        };
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(5.)
                .default_value(opacity * 100.)
        });
        self.new_tab_page._opacity_slider =
            Some(cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                this.set_new_tab_page_opacity(value.start() / 100., cx);
            }));
        let theme = self.theme;
        let entries = vec![
            Entry::Custom(Rc::new(move |_, cx| opacity_row(&slider, theme, cx))),
            Entry::Separator,
            Entry::item(
                "Show Most Visited Sites",
                on_browser(&browser, move |this, _, cx| {
                    this.ui_state.borrow_mut().hide_top_sites = shows_top_sites;
                    this.save_ui_state(cx);
                    cx.notify();
                }),
            )
            .checked(shows_top_sites),
            Entry::item(
                "Show Removed Sites Again",
                on_browser(&browser, |this, _, cx| {
                    this.ui_state.borrow_mut().removed_top_sites.clear();
                    this.save_ui_state(cx);
                    this.query_top_sites();
                }),
            )
            .enabled(has_removed_sites),
            Entry::Separator,
            Entry::item(
                "Change Theme\u{2026}",
                on_browser(&browser, |this, window, cx| {
                    this.toggle_theme_picker(&super::SelectTheme, window, cx)
                }),
            )
            .shortcut(super::SelectTheme),
            Entry::item(
                "Browse Zed Themes\u{2026}",
                on_browser(&browser, |this, window, cx| {
                    this.browse_zed_themes(&super::BrowseThemes, window, cx)
                }),
            ),
        ];
        self.show_chrome_menu(entries, window, cx);
    }

    fn remove_top_site(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.new_tab_page.top_sites.len() {
            return;
        }
        let site = self.new_tab_page.top_sites.remove(index);
        self.ui_state
            .borrow_mut()
            .removed_top_sites
            .push(site.title.to_string());
        self.save_ui_state(cx);
        self.query_top_sites();
        cx.notify();
    }

    pub(super) fn set_new_tab_page_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        self.ui_state.borrow_mut().new_tab_page_opacity = Some(opacity.clamp(0., 1.));
        self.save_ui_state(cx);
        cx.notify();
    }
}

fn opacity_row(slider: &Entity<SliderState>, theme: Theme, cx: &mut App) -> AnyElement {
    let percent = slider.read(cx).value().start().round() as i64;
    div()
        .id("new-tab-page-opacity")
        .flex_1()
        .min_w(px(200.))
        .flex()
        .flex_col()
        .gap_1p5()
        .py_1()
        // A click or a drag on the slider must not close the menu. So the user can move the slider again.
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .gap_3()
                .child(div().flex_1().child("Background Opacity"))
                .child(
                    div()
                        .text_color(theme.muted_text)
                        .child(format!("{percent}%")),
                ),
        )
        .child(
            div()
                .debug_selector(|| "new-tab-page-opacity-slider".into())
                .child(Slider::new(slider).accessibility_label("Background Opacity")),
        )
        .into_any_element()
}

/// A tab that has no URL yet waits for the engine to report one. A tab opened for a link shows the link's page next,
/// so treating it as the new tab page would flash that page.
pub(super) fn is_new_tab_page(url: &str) -> bool {
    url == NEW_TAB_PAGE_URL
}

fn without_fragment(url: &str) -> &str {
    url.split_once('#').map_or(url, |(address, _)| address)
}

pub(crate) const NEW_TAB_PAGE_URL: &str = "about:newtab";

/// Removing a site also removes its subdomains, which Ladybird would offer in its place.
fn is_removed(host: &str, removed: &[String]) -> bool {
    removed.iter().any(|site| {
        host == site
            || host
                .strip_suffix(site.as_str())
                .is_some_and(|rest| rest.ends_with('.'))
    })
}
