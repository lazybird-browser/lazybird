//! Swiping two fingers left or right on the touchpad to go back or forward. The engine says when a gesture is one that
//! the page cannot scroll by; the page view then has AppKit track the rest of it as a swipe, while an arrow slides in
//! from the side it goes to. The swipe goes once the arrow is all the way in when the fingers lift.

use std::time::Duration;

use futures::StreamExt as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Task, Window, div, ease_out_quint,
    prelude::*, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use super::Browser;
use crate::{engine::TabId, page_view::SwipeUpdate, theme::Theme};

const INDICATOR_SIZE: f32 = 44.;
/// How far into the page the indicator goes once the swipe would go.
const INDICATOR_TRAVEL: f32 = 72.;
/// How long the indicator takes to leave once the fingers lift.
const INDICATOR_EXIT: Duration = Duration::from_millis(220);

pub(super) struct Swipe {
    tab: TabId,
    back: bool,
    progress: f32,
    /// Whether the fingers lifted, and whether the swipe went then.
    finished: Option<bool>,
    _task: Task<()>,
}

impl Browser {
    pub(super) fn swipe_available(
        &mut self,
        tab: TabId,
        gesture: u64,
        back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab != Some(tab)
            || self
                .swipe
                .as_ref()
                .is_some_and(|swipe| swipe.finished.is_none())
        {
            return;
        }
        let Some(page_view) = &self.page_view else {
            return;
        };
        let (updates, mut received) = futures::channel::mpsc::unbounded::<SwipeUpdate>();
        // AppKit calls the handler while it dispatches the gesture's events, so the browser hears of each update once
        // it is done.
        let tracks = page_view.track_swipe(gesture, back, move |update| {
            updates.unbounded_send(update).ok();
        });
        if !tracks {
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Some(update) = received.next().await {
                let done = this
                    .update(cx, |this, cx| this.swipe_updated(update, cx))
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
            cx.background_executor().timer(INDICATOR_EXIT).await;
            this.update(cx, |this, cx| {
                if this
                    .swipe
                    .as_ref()
                    .is_some_and(|swipe| swipe.finished.is_some())
                {
                    this.swipe = None;
                    cx.notify();
                }
            })
            .ok();
        });
        self.swipe = Some(Swipe {
            tab,
            back,
            progress: 0.,
            finished: None,
            _task: task,
        });
    }

    /// Follows the swipe, which goes back or forward once the fingers lift if it went far enough. Returns whether the
    /// fingers lifted.
    fn swipe_updated(&mut self, update: SwipeUpdate, cx: &mut Context<Self>) -> bool {
        let Some(swipe) = &mut self.swipe else {
            return true;
        };
        swipe.progress = update.progress as f32;
        swipe.finished = update.finished;
        cx.notify();
        let Some(navigates) = update.finished else {
            return false;
        };
        if navigates && let Some(engine) = &self.engine {
            if swipe.back {
                engine.go_back(swipe.tab);
            } else {
                engine.go_forward(swipe.tab);
            }
        }
        true
    }

    /// The arrow at the side of the page that the swipe goes to.
    pub(super) fn render_swipe_indicator(&self, theme: Theme) -> Option<AnyElement> {
        let swipe = self.swipe.as_ref()?;
        if self.active_tab != Some(swipe.tab) {
            return None;
        }
        let ready = swipe.progress >= 1.;
        let offset = -INDICATOR_SIZE + (INDICATOR_SIZE + INDICATOR_TRAVEL) * ease(swipe.progress);
        let indicator = div()
            .absolute()
            .top(gpui::relative(0.5))
            .mt(px(-INDICATOR_SIZE / 2.))
            .size(px(INDICATOR_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .shadow_lg()
            .border_1()
            .border_color(theme.border)
            .bg(if ready { theme.accent } else { theme.surface })
            .text_color(if ready { gpui::white() } else { theme.text })
            .child(
                Icon::new(if swipe.back {
                    IconName::ArrowLeft
                } else {
                    IconName::ArrowRight
                })
                .size(px(20.)),
            );
        let indicator = if swipe.back {
            indicator.left(px(offset))
        } else {
            indicator.right(px(offset))
        };
        Some(match swipe.finished {
            None => indicator.into_any_element(),
            // Once the fingers lift, the arrow fades.
            Some(_) => indicator
                .with_animation(
                    ("swipe-exit", swipe.back as usize),
                    Animation::new(INDICATOR_EXIT).with_easing(ease_out_quint()),
                    |indicator, delta| indicator.opacity(1. - delta),
                )
                .into_any_element(),
        })
    }
}

/// The indicator moves less the further the fingers go, as if against a spring.
fn ease(progress: f32) -> f32 {
    1. - (1. - progress.clamp(0., 1.)).powi(2)
}
