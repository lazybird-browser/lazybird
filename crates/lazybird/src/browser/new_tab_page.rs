//! GPUI draws the new tab page in place of Ladybird's about:newtab. The user sets the opacity of the page's background.
//! Where the background is not opaque, the window shows what is behind it, blurred.

use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use base64::{Engine as _, prelude::BASE64_STANDARD as BASE64};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, BoxShadow, ColorSpace, Context, Entity,
    Image, ImageFormat, MouseMoveEvent, Pixels, Point, SharedString, Stateful, Subscription, Task,
    Window, canvas, div, ease_out_quint, img, linear_color_stop, linear_gradient, point,
    prelude::*, px,
};
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit_assets::IconName;

use super::{
    Browser, EngineState, bookmarks_bar::EditorKind, page_popups::Entry, tabs::on_browser,
};
use crate::{
    engine::HistoryPage,
    hub::Hub,
    theme::Theme,
    ui_state::{EditedTopSite, TOP_SITE_COUNTS},
};

const TOP_SITE_WIDTH: f32 = 112.;
const TOP_SITE_GAP: f32 = 8.;
const GLOW_SIZE: f32 = 8.;

pub(super) struct TopSite {
    /// The place among those that the page has. When the history has few sites, places before it can be empty.
    position: usize,
    is_edited: bool,
    url: SharedString,
    site_key: SharedString,
    pub(super) title: SharedString,
    pub(super) favicon: Option<Arc<Image>>,
}

impl TopSite {
    fn most_visited(page: &HistoryPage, position: usize) -> Self {
        Self {
            position,
            is_edited: false,
            url: page.url.clone().into(),
            site_key: page.site_key.clone().into(),
            title: title_or_address(&page.title, &page.site_key, &page.url),
            favicon: page.favicon_png.clone().map(favicon_image),
        }
    }

    fn edited(site: &EditedTopSite) -> Self {
        Self {
            position: site.position,
            is_edited: true,
            url: site.url.clone().into(),
            site_key: site.site_key.clone().into(),
            title: title_or_address(&site.title, &site.site_key, &site.url),
            favicon: site
                .favicon_png
                .as_ref()
                .and_then(|png| BASE64.decode(png).ok())
                .map(favicon_image),
        }
    }

    fn address(&self) -> SharedString {
        if self.site_key.is_empty() {
            self.url.clone()
        } else {
            self.site_key.clone()
        }
    }
}

fn title_or_address(title: &str, site_key: &str, url: &str) -> SharedString {
    [title.trim(), site_key, url]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default()
        .to_owned()
        .into()
}

fn favicon_image(png: Vec<u8>) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::PNG, png))
}

fn shrink_favicon(png: Vec<u8>) -> Vec<u8> {
    crate::favicon::shrink_favicon_png(png, crate::favicon::NEW_TAB_PAGE_FAVICON)
}

/// The favicon as [`EditedTopSite`] keeps it.
pub(super) fn encode_favicon(png: Vec<u8>) -> String {
    BASE64.encode(shrink_favicon(png))
}

#[derive(Default)]
pub(super) struct NewTabPage {
    pub(super) top_sites: Vec<TopSite>,
    /// The most visited site first, also those that the user removed or edited.
    most_visited: Vec<HistoryPage>,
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
        let tab = self.active_tab;
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_tab(tab);
            location_bar.set_url(&url, address, window, cx)
        });
    }

    fn custom_new_tab_page(&self, cx: &App) -> Option<SharedString> {
        if self.privacy.is_private() {
            return None;
        }
        Hub::global(cx).custom_new_tab_page()
    }

    pub(super) fn active_tab_shows_custom_new_tab_page(&self, cx: &App) -> bool {
        self.active_tab()
            .is_some_and(|tab| self.is_custom_new_tab_page(&tab.url, cx))
    }

    /// The page of an extension can change the fragment of its address, as a page with views of its own does.
    pub(super) fn is_custom_new_tab_page(&self, url: &str, cx: &App) -> bool {
        self.custom_new_tab_page(cx)
            .is_some_and(|page| without_fragment(url) == without_fragment(&page))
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
        // The history can have a favicon by now, from another page of the site.
        if let Some(engine) = &self.engine {
            for site in &self.ui_state.borrow().edited_top_sites {
                if site.favicon_png.is_none() {
                    engine.query_site_details(&site.url);
                }
            }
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

    /// The answer updates the page in every window.
    fn query_top_sites(&self) {
        let limit = {
            let ui_state = self.ui_state.borrow();
            // The engine knows neither the removed sites nor the edited ones, which hide a site each and take a place.
            // So it sends enough sites to fill their places.
            ui_state.top_site_count()
                + ui_state.removed_top_sites.len()
                + ui_state.edited_top_sites.len()
        };
        if let Some(engine) = &self.engine {
            engine.query_top_sites(limit);
        }
    }

    pub(super) fn set_most_visited_sites(
        &mut self,
        mut pages: Vec<HistoryPage>,
        cx: &mut Context<Self>,
    ) {
        for page in &mut pages {
            page.favicon_png = page.favicon_png.take().map(shrink_favicon);
        }
        self.new_tab_page.most_visited = pages;
        self.arrange_top_sites(cx);
    }

    /// Puts the edited sites in their places, and the most visited sites in the places between them.
    fn arrange_top_sites(&mut self, cx: &mut Context<Self>) {
        let ui_state = self.ui_state.borrow();
        let count = ui_state.top_site_count();
        let edited: Vec<_> = ui_state
            .edited_top_sites
            .iter()
            .filter(|site| site.position < count)
            .collect();
        let mut most_visited = self.new_tab_page.most_visited.iter().filter(|page| {
            !is_removed(&page.site_key, &ui_state.removed_top_sites)
                && !edited.iter().any(|site| {
                    site.site_key == page.site_key
                        || is_removed(&page.site_key, std::slice::from_ref(&site.replaced_site))
                })
        });
        self.new_tab_page.top_sites = (0..count)
            .filter_map(
                |position| match edited.iter().find(|site| site.position == position) {
                    Some(site) => Some(TopSite::edited(site)),
                    None => most_visited
                        .next()
                        .map(|page| TopSite::most_visited(page, position)),
                },
            )
            .collect();
        cx.notify();
    }

    pub(super) fn edit_top_site(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(site) = self.new_tab_page.top_sites.get(index) else {
            return;
        };
        let saved = self
            .ui_state
            .borrow()
            .edited_top_sites
            .iter()
            .find(|edited| site.is_edited && edited.position == site.position)
            .cloned();
        let site = saved.unwrap_or_else(|| EditedTopSite {
            position: site.position,
            replaced_site: site.site_key.to_string(),
            url: site.url.to_string(),
            site_key: site.site_key.to_string(),
            title: site.title.to_string(),
            favicon_png: site
                .favicon
                .as_ref()
                .map(|favicon| BASE64.encode(favicon.bytes())),
        });
        self.open_bookmark_editor(EditorKind::TopSite(site), window, cx);
    }

    pub(super) fn automation_top_sites(&self) -> serde_json::Value {
        self.new_tab_page
            .top_sites
            .iter()
            .map(|site| {
                serde_json::json!({
                    "title": site.title.as_ref(),
                    "url": site.url.as_ref(),
                    "has_favicon": site.favicon.is_some(),
                })
            })
            .collect()
    }

    pub(super) fn save_top_site(&mut self, site: EditedTopSite, cx: &mut Context<Self>) {
        {
            let edited = &mut self.ui_state.borrow_mut().edited_top_sites;
            edited.retain(|other| other.position != site.position);
            edited.push(site);
        }
        self.save_ui_state(cx);
        self.arrange_top_sites(cx);
        self.query_top_sites();
    }

    pub(super) fn site_details_arrived(
        &mut self,
        address: &str,
        page: Option<HistoryPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.top_site_address_checked(address, page.as_ref(), window, cx);
        self.synced_favicon_arrived(address, page.as_ref(), cx);
        let is_edited_site =
            |site: &EditedTopSite| without_fragment(&site.url) == without_fragment(address);
        if !self
            .ui_state
            .borrow()
            .edited_top_sites
            .iter()
            .any(is_edited_site)
        {
            return;
        }
        let Some(favicon) = page.and_then(|page| page.favicon_png).map(encode_favicon) else {
            return;
        };
        let mut is_new = false;
        for site in &mut self.ui_state.borrow_mut().edited_top_sites {
            if is_edited_site(site) && site.favicon_png.as_ref() != Some(&favicon) {
                site.favicon_png = Some(favicon.clone());
                is_new = true;
            }
        }
        if is_new {
            self.save_ui_state(cx);
        }
        // The windows share the state. So another window can have the new favicon already.
        self.arrange_top_sites(cx);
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
        let columns = if page.top_sites.len() > 8 { 6. } else { 4. };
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
                .w(px(TOP_SITE_WIDTH))
                .p_3()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .rounded_xl()
                .hover(|this| this.bg(theme.text.opacity(0.06)))
                // Unlike the browser's other controls, a site is a link.
                .cursor_pointer()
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
                        .flex()
                        .flex_col()
                        .text_center()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.text)
                                .truncate()
                                .child(site.title.clone()),
                        )
                        // It keeps its room while it is hidden, so that the page does not move under the pointer.
                        .child(
                            div()
                                .debug_selector(move || format!("top-site-address-{index}"))
                                .text_size(px(11.))
                                .text_color(theme.muted_text)
                                .truncate()
                                .invisible()
                                .group_hover("top-site", |this| this.visible())
                                .child(site.address()),
                        ),
                )
                .child(
                    top_site_button("edit-top-site", index, IconName::Pencil, "Edit", theme)
                        .left(px(4.))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            // The tile under the button would open the site.
                            cx.stop_propagation();
                            this.edit_top_site(index, window, cx);
                        })),
                )
                .child(
                    top_site_button("remove-top-site", index, IconName::X, "Remove", theme)
                        .right(px(4.))
                        .on_click(cx.listener(move |this, _, _, cx| {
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
                    .when(!page.top_sites.is_empty(), |this| {
                        this.child(
                            div()
                                .max_w(px(columns * TOP_SITE_WIDTH + (columns - 1.) * TOP_SITE_GAP))
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .gap(px(TOP_SITE_GAP))
                                .children(tiles),
                        )
                    }),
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
                    .child(gpui_component::Icon::new(IconName::Settings).size(px(16.)))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show_new_tab_page_menu(window, cx)),
                    ),
            )
            .into_any_element()
    }

    fn show_new_tab_page_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browser = cx.entity().downgrade();
        let (top_site_count, has_removed_sites, opacity) = {
            let ui_state = self.ui_state.borrow();
            (
                ui_state.top_site_count(),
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
        let top_site_counts = TOP_SITE_COUNTS
            .into_iter()
            .map(|count| {
                let label = match count {
                    0 => "None".to_owned(),
                    _ => count.to_string(),
                };
                Entry::item(
                    label,
                    on_browser(&browser, move |this, _, cx| {
                        this.ui_state.borrow_mut().top_site_count = Some(count);
                        this.save_ui_state(cx);
                        this.arrange_top_sites(cx);
                        this.query_top_sites();
                    }),
                )
                .checked(count == top_site_count)
            })
            .collect();
        let entries = vec![
            Entry::Custom(Rc::new(move |_, cx| opacity_row(&slider, theme, cx))),
            Entry::Separator,
            Entry::submenu("Most Visited Sites", top_site_counts),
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
        let Some(site) = self.new_tab_page.top_sites.get(index) else {
            return;
        };
        {
            let ui_state = &mut *self.ui_state.borrow_mut();
            let mut hosts = vec![site.site_key.to_string()];
            if site.is_edited {
                // The site that it replaced would come back in its place.
                hosts.extend(
                    ui_state
                        .edited_top_sites
                        .extract_if(.., |edited| edited.position == site.position)
                        .map(|edited| edited.replaced_site),
                );
            }
            for host in hosts {
                if !host.is_empty() && !ui_state.removed_top_sites.contains(&host) {
                    ui_state.removed_top_sites.push(host);
                }
            }
        }
        self.save_ui_state(cx);
        self.arrange_top_sites(cx);
        self.query_top_sites();
    }

    pub(super) fn set_new_tab_page_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        self.ui_state.borrow_mut().new_tab_page_opacity = Some(opacity.clamp(0., 1.));
        self.save_ui_state(cx);
        cx.notify();
    }
}

/// A button in an upper corner of a site, which shows while the pointer is on the site.
fn top_site_button(
    name: &'static str,
    index: usize,
    icon: IconName,
    tooltip: &'static str,
    theme: Theme,
) -> Stateful<gpui::Div> {
    div()
        .id((name, index))
        .debug_selector(move || format!("{name}-{index}"))
        .absolute()
        .top(px(4.))
        .size(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_color(theme.muted_text)
        .invisible()
        .group_hover("top-site", |this| this.visible())
        .hover(|this| this.bg(theme.text.opacity(0.1)).text_color(theme.text))
        .child(gpui_component::Icon::new(icon).size(px(12.)))
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tooltip).build(window, cx))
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
