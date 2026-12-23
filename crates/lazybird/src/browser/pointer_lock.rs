use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, KeyDownEvent, Task, Window, div, prelude::*, px,
};

use super::Browser;
use crate::{
    engine::{KeyEventKind, TabId},
    page::modifier_bits,
    theme::Theme,
};

/// Other browsers show their notice for about as long.
const NOTICE_DURATION: Duration = Duration::from_secs(4);
const NOTICE_FADE: Duration = Duration::from_millis(400);

pub(super) struct PointerLock {
    tab: TabId,
    host: Option<String>,
    notice: Notice,
    /// Hides the notice, then removes it once it faded.
    _notice_timer: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Shown,
    Fading,
    Hidden,
}

impl PointerLock {
    pub(super) fn tab(&self) -> TabId {
        self.tab
    }

    pub(super) fn shows_notice(&self) -> bool {
        self.notice != Notice::Hidden
    }

    pub(super) fn notice_text(&self) -> String {
        let holder = self.host.as_deref().unwrap_or("This page");
        format!("{holder} has control of your pointer. Press Esc to show your cursor.")
    }
}

impl Browser {
    pub(super) fn pointer_lock_changed(
        &mut self,
        tab: TabId,
        locked: bool,
        host: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !locked {
            if self
                .pointer_lock
                .as_ref()
                .is_some_and(|lock| lock.tab == tab)
            {
                self.release_pointer_lock(false, cx);
            }
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if self
            .pointer_lock
            .as_ref()
            .is_some_and(|lock| lock.tab != tab)
        {
            self.release_pointer_lock(true, cx);
        }
        // GPUI reports only where the pointer is over copies of frames, so only the native page view holds the pointer.
        // A test's pages are copies of their frames, which stand in for the native view.
        let held = self.may_keep_pointer_lock(tab, window)
            && match self.native_page_view_of(tab) {
                Some(view) => view.hold_pointer(),
                None => cx.is_test(),
            };
        if !held {
            engine.exit_pointer_lock(tab);
            return;
        }
        engine.pointer_captured(tab);
        let notice_timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(NOTICE_DURATION).await;
            let set_notice = |notice, cx: &mut gpui::AsyncWindowContext| {
                this.update(cx, |this, cx| {
                    if let Some(lock) = &mut this.pointer_lock {
                        lock.notice = notice;
                    }
                    cx.notify();
                })
            };
            if set_notice(Notice::Fading, cx).is_err() {
                return;
            }
            cx.background_executor().timer(NOTICE_FADE).await;
            set_notice(Notice::Hidden, cx).ok();
        });
        self.pointer_lock = Some(PointerLock {
            tab,
            host,
            notice: Notice::Shown,
            _notice_timer: Some(notice_timer),
        });
        cx.notify();
    }

    /// The pointer stays locked only while its page is the active page of the active window, and has the keyboard, as in
    /// other browsers.
    fn may_keep_pointer_lock(&self, tab: TabId, window: &Window) -> bool {
        self.active_tab == Some(tab)
            && window.is_window_active()
            && self.active_pane_focus().is_focused(window)
    }

    /// Each change that ends the lock, as another tab, another window, a closed tab or a field that takes the keyboard,
    /// draws the window again. So the window checks the lock as it draws, and needs no hook in each of them.
    pub(super) fn end_lost_pointer_lock(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(lock) = &self.pointer_lock
            && !self.may_keep_pointer_lock(lock.tab, window)
        {
            self.release_pointer_lock(true, cx);
        }
    }

    /// `tell_engine` is false when the engine ended the lock, or will end it.
    pub(super) fn release_pointer_lock(&mut self, tell_engine: bool, cx: &mut Context<Self>) {
        let Some(lock) = self.pointer_lock.take() else {
            return;
        };
        // The pane that held the pointer may show another tab by now.
        for view in self.native_page_views() {
            view.release_pointer();
        }
        if tell_engine && let Some(engine) = &self.engine {
            engine.exit_pointer_lock(lock.tab);
        }
        cx.notify();
    }

    /// Esc gives the pointer back before anything else takes the key, wherever the keyboard is.
    pub(super) fn escape_pointer_lock(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "escape" {
            return;
        }
        let Some(tab) = self.pointer_lock.as_ref().map(|lock| lock.tab) else {
            return;
        };
        cx.stop_propagation();
        self.release_pointer_lock(false, cx);
        // Ladybird ends the lock on the key, and keeps the key and its release from the page, which an exit of the lock
        // would let through.
        if let Some(engine) = &self.engine {
            engine.key_event(
                tab,
                KeyEventKind::Down,
                "escape",
                None,
                modifier_bits(&event.keystroke.modifiers),
                event.is_held,
            );
        }
    }

    pub(super) fn render_pointer_lock_notice(&self, theme: Theme) -> Option<AnyElement> {
        let lock = self
            .pointer_lock
            .as_ref()
            .filter(|lock| lock.shows_notice())?;
        let fading = lock.notice == Notice::Fading;
        let notice = div()
            .debug_selector(|| "pointer-lock-notice".into())
            .px_4()
            .py_2()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .text_color(theme.text)
            .child(lock.notice_text());
        // The notice takes no mouse events, so the page still gets those of a cursor that it locked under the notice.
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .pt(px(16.))
                .flex()
                .justify_center()
                .map(|this| {
                    if fading {
                        this.child(notice.with_animation(
                            "pointer-lock-notice-fade",
                            Animation::new(NOTICE_FADE),
                            |notice, delta| notice.opacity(1. - delta),
                        ))
                    } else {
                        this.child(notice)
                    }
                })
                .into_any_element(),
        )
    }
}
