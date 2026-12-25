//! The picture in a preview shows the page as the Compositor last showed it. A tab gets a new picture when another tab
//! replaces it, and again when the card opens. So a tab that never showed has no picture.

use std::{sync::Arc, time::Duration};

use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Pixels, Point, RenderImage, Task, Window,
    anchored, deferred, div, ease_out_quint, img, point, prelude::*, px,
};

use crate::browser::{
    Browser, TabLayout, new_tab_page::is_new_tab_page, sidebar::RAIL_WIDTH,
    tabs::strip::TAB_STRIP_HEIGHT,
};
use crate::{engine::TabId, theme::Theme};

const PREVIEW_DELAY: Duration = Duration::from_millis(500);
const CARD_WIDTH: f32 = 280.;

pub(in crate::browser) struct HoveredTab {
    tab: TabId,
    /// `None` until the card shows.
    position: Option<Point<Pixels>>,
    _show: Task<()>,
}

impl HoveredTab {
    pub(in crate::browser) fn tab_id(&self) -> TabId {
        self.tab
    }
}

impl Browser {
    pub(in crate::browser) fn tab_hovered(
        &mut self,
        tab: TabId,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hovered {
            if self
                .hovered_tab
                .as_ref()
                .is_some_and(|hovered| hovered.tab == tab)
            {
                self.hovered_tab = None;
                cx.notify();
            }
            return;
        }
        let show = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PREVIEW_DELAY).await;
            this.update_in(cx, |this, window, cx| {
                this.show_tab_preview(tab, window, cx)
            })
            .ok();
        });
        self.hovered_tab = Some(HoveredTab {
            tab,
            position: None,
            _show: show,
        });
    }

    fn show_tab_preview(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let pointer = window.mouse_position();

        let position = match self.tab_layout() {
            TabLayout::Horizontal => {
                point(pointer.x - px(CARD_WIDTH / 2.), px(TAB_STRIP_HEIGHT + 4.))
            }
            TabLayout::Vertical | TabLayout::Sidebar => {
                let width = if self.sidebar.expanded || self.sidebar.peek {
                    self.sidebar.width
                } else {
                    RAIL_WIDTH
                };
                let x = if self.sidebar_on_right() {
                    window.viewport_size().width - px(width + CARD_WIDTH + 8.)
                } else {
                    px(width + 8.)
                };
                point(x, pointer.y - px(24.))
            }
        };
        let shows_new_tab_page = self
            .tabs
            .iter()
            .any(|shown| shown.id == tab && is_new_tab_page(&shown.url));
        let Some(hovered) = &mut self.hovered_tab else {
            return;
        };
        if hovered.tab != tab || shows_new_tab_page {
            return;
        }
        hovered.position = Some(position);
        // A tab that shows its page has a fresh picture of it. Another tab has only the picture of what it showed
        // last. So ask the engine for a new picture.
        if let Some(engine) = &self.engine
            && !self.tab_is_shown(tab)
        {
            engine.request_preview(tab);
        }
        cx.notify();
    }

    /// When the page area shows the tab, a preview of the tab adds nothing.
    fn tab_is_shown(&self, tab: TabId) -> bool {
        self.active_tab == Some(tab) || self.is_split(tab)
    }

    pub(in crate::browser) fn set_tab_preview(
        &mut self,
        tab: TabId,
        preview: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(preview) = preview else {
            return;
        };
        let previous = self
            .tab_mut(tab)
            .and_then(|tab| tab.preview.replace(preview));
        if let Some(previous) = previous {
            cx.drop_image(previous, Some(window));
        }
        cx.notify();
    }

    pub(in crate::browser) fn render_tab_preview(&self, theme: Theme) -> Option<AnyElement> {
        // The preview hides while a menu is open, as a tooltip does.
        if self.page_popup_is_open() {
            return None;
        }
        let hovered = self.hovered_tab.as_ref()?;
        let position = hovered.position?;
        if self.tab_is_shown(hovered.tab) && self.tab_layout() == TabLayout::Horizontal {
            return None;
        }
        let tab = self.tabs.iter().find(|tab| tab.id == hovered.tab)?;
        if is_new_tab_page(&tab.url) {
            return None;
        }
        let title = if tab.title.is_empty() {
            "New Tab".into()
        } else {
            tab.title.clone()
        };
        let site = tab
            .url
            .split_once("://")
            .map(|(_, rest)| {
                rest.split(['/', '?', '#'])
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_else(|| tab.url.to_string());

        let picture: Option<AnyElement> = tab.preview.clone().map(|preview| {
            let size = preview.size(0);
            let height = CARD_WIDTH * size.height.0 as f32 / size.width.0.max(1) as f32;
            img(preview)
                .w(px(CARD_WIDTH))
                .h(px(height.min(CARD_WIDTH * 0.75)))
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element()
        });

        Some(
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "tab-preview".into())
                            .w(px(CARD_WIDTH))
                            .rounded_lg()
                            .overflow_hidden()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xl()
                            .text_color(theme.text)
                            .font_family(".SystemUIFont")
                            .children(picture.map(|picture| {
                                div()
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .bg(gpui::white())
                                    .child(picture)
                            }))
                            .child(
                                div()
                                    .p_2()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .line_clamp(2)
                                            .child(title),
                                    )
                                    .when(!site.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(theme.muted_text)
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(site),
                                        )
                                    }),
                            )
                            .with_animation(
                                ("tab-preview", hovered.tab as usize),
                                Animation::new(Duration::from_millis(160))
                                    .with_easing(ease_out_quint()),
                                |card, delta| card.opacity(delta),
                            ),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
