//! Previews of tabs: resting the pointer on a tab shows a card with a picture of its page, as the Compositor last showed
//! it, its title and its site. The picture of a tab is taken when another one replaces it, and again when the card
//! opens, so a tab that was never shown has none.

use std::{sync::Arc, time::Duration};

use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Pixels, Point, RenderImage, Task, Window,
    anchored, deferred, div, ease_out_quint, img, point, prelude::*, px,
};

use super::{Browser, TabLayout, sidebar::RAIL_WIDTH, tab_strip::TAB_STRIP_HEIGHT};
use crate::{engine::TabId, theme::Theme};

/// How long the pointer rests on a tab before its card shows.
const PREVIEW_DELAY: Duration = Duration::from_millis(500);
const CARD_WIDTH: f32 = 280.;

pub(super) struct HoveredTab {
    tab: TabId,
    /// Where the card goes, once it shows.
    position: Option<Point<Pixels>>,
    _show: Task<()>,
}

impl HoveredTab {
    pub(super) fn tab_id(&self) -> TabId {
        self.tab
    }
}

impl Browser {
    /// Shows a preview of the tab while the pointer rests on it.
    pub(super) fn tab_hovered(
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
        // The card goes beside the sidebar, at the tab's height, or under the tab strip.
        let position = match self.tab_layout() {
            TabLayout::Horizontal => {
                point(pointer.x - px(CARD_WIDTH / 2.), px(TAB_STRIP_HEIGHT + 4.))
            }
            TabLayout::Vertical | TabLayout::Sidebar => {
                let width = if self.sidebar_expanded || self.sidebar_peek {
                    self.sidebar_width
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
        let Some(hovered) = &mut self.hovered_tab else {
            return;
        };
        if hovered.tab != tab {
            return;
        }
        hovered.position = Some(position);
        // A tab that shows its page has a fresh picture of it; another one has what it showed last.
        if let Some(engine) = &self.engine
            && !self.tab_is_shown(tab)
        {
            engine.request_preview(tab);
        }
        cx.notify();
    }

    /// Whether the page area shows the tab now, which leaves its preview nothing to add.
    fn tab_is_shown(&self, tab: TabId) -> bool {
        self.active_tab == Some(tab) || self.is_split(tab)
    }

    pub(super) fn set_tab_preview(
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

    pub(super) fn render_tab_preview(&self, theme: Theme) -> Option<AnyElement> {
        let hovered = self.hovered_tab.as_ref()?;
        let position = hovered.position?;
        if self.tab_is_shown(hovered.tab) && self.tab_layout() == TabLayout::Horizontal {
            return None;
        }
        let tab = self.tabs.iter().find(|tab| tab.id == hovered.tab)?;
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
                            // The card fades in.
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
