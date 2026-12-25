//! The engine reports when the page cannot scroll by a gesture. Then the page view has AppKit track the rest of the
//! gesture as a swipe. The swipe goes back or forward only if the arrow is all the way in when the fingers lift.

use std::time::Duration;

use futures::{StreamExt as _, channel::mpsc::UnboundedReceiver};
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Task, Window, div, ease_out_quint,
    prelude::*, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use super::Browser;
use crate::{engine::TabId, page_view::SwipeUpdate, theme::Theme};

const INDICATOR_SIZE: f32 = 44.;

/// The gap between the indicator and the side of the page when the indicator is all the way in.
const INDICATOR_INSET: f32 = 10.;

/// How far the indicator slides in while it fades in. It starts partly behind the side of the page.
const INDICATOR_TRAVEL: f32 = 24.;

/// The part of the swipe after which the indicator is fully opaque.
const INDICATOR_FADE_IN: f32 = 0.5;

const INDICATOR_EXIT: Duration = Duration::from_millis(220);

pub(super) struct Swipe {
    tab: TabId,
    back: bool,
    progress: f32,
    /// `None` while the fingers are down. After they lift, `true` when the swipe goes back or forward.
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
        let (updates, received) = futures::channel::mpsc::unbounded::<SwipeUpdate>();
        // AppKit calls the handler while it dispatches the gesture's events. So the handler only queues each update,
        // and the browser reads it after AppKit is done.
        let tracks = page_view.track_swipe(gesture, back, move |update| {
            updates.unbounded_send(update).ok();
        });
        if tracks {
            self.follow_swipe(tab, back, received, window, cx);
        }
    }

    /// Shows the swipe as its updates come, and goes back or forward when it ends far enough.
    pub(super) fn follow_swipe(
        &mut self,
        tab: TabId,
        back: bool,
        mut received: UnboundedReceiver<SwipeUpdate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    /// Returns true when the fingers lifted or the swipe is gone.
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

    pub(super) fn render_swipe_indicator(&self, theme: Theme) -> Option<AnyElement> {
        let swipe = self.swipe.as_ref()?;
        if self.active_tab != Some(swipe.tab) {
            return None;
        }
        let ready = swipe.progress >= 1.;
        let offset = INDICATOR_INSET - INDICATOR_TRAVEL * (1. - ease(swipe.progress));
        let opacity = ease(swipe.progress / INDICATOR_FADE_IN);
        let indicator = div()
            .debug_selector(|| "swipe-indicator".into())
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
        let back = swipe.back;
        let place = move |indicator: gpui::Div, offset: f32| {
            if back {
                indicator.left(px(offset))
            } else {
                indicator.right(px(offset))
            }
        };
        Some(match swipe.finished {
            None => place(indicator, offset).opacity(opacity).into_any_element(),

            Some(navigates) => {
                // A cancelled swipe slides the indicator back out the way it came in.
                let exit_travel = if navigates { 0. } else { INDICATOR_TRAVEL };
                indicator
                    .with_animation(
                        ("swipe-exit", back as usize),
                        Animation::new(INDICATOR_EXIT).with_easing(ease_out_quint()),
                        move |indicator, delta| {
                            place(indicator, offset - exit_travel * delta)
                                .opacity(opacity * (1. - delta))
                        },
                    )
                    .into_any_element()
            }
        })
    }
}

fn ease(progress: f32) -> f32 {
    1. - (1. - progress.clamp(0., 1.)).powi(2)
}
