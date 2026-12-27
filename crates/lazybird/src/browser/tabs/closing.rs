//! Closing the tabs that the user asked to close. A page can ask whether to leave it, as when the user would lose what
//! they typed. The tabs with such pages show and ask one after another, since a page asks only in the tab that shows.
//! The other tabs close at once.
//!
//! Before a window closes or the app quits, the pages ask in the same way, but every tab stays until all of them agree.
//! While the user answers one page, a page that agreed can load another document. Then it is asked again.

use std::collections::VecDeque;

use gpui::{Context, Window};

use crate::{
    browser::{Browser, Tab, prompts::dialogs::PageDialog},
    engine::{DialogKind, TabId},
    hub::Hub,
};

/// What happens when every page of the window lets the user leave it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Leaving {
    CloseWindow,
    /// The hub asks the next window, and then the app quits.
    Quit,
}

#[derive(Default)]
pub(in crate::browser) struct CloseQueue {
    /// The engine asks the page of this tab, and answers with `EngineEvent::CloseAnswered`.
    asking: Option<TabId>,
    /// The tab asked last, which still shows when the user chose to stay on its page.
    asked: Option<TabId>,
    waiting: VecDeque<TabId>,
    /// The tab that showed before the browser showed a tab to ask in it. It shows again when that tab closes.
    return_to: Option<TabId>,
    /// While this is set, a page that agrees does not close its tab, since a later page can still keep the window.
    leaving: Option<Leaving>,
}

impl Tab {
    fn may_have_a_question(&self) -> bool {
        !self.unloaded && self.crash.is_none()
    }
}

impl Browser {
    pub(in crate::browser) fn close_tab(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_tabs(vec![tab], window, cx);
    }

    pub(in crate::browser) fn close_tabs(
        &mut self,
        tabs: Vec<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for tab in tabs {
            // A second request does not close the tab over the question of its page.
            if self.close_queue.asking == Some(tab) || self.close_queue.waiting.contains(&tab) {
                continue;
            }
            if self.page_may_ask_to_stay(tab) {
                self.close_queue.waiting.push_back(tab);
            } else {
                self.close_tab_without_asking(tab, window, cx);
            }
        }
        self.ask_next_tab_to_close(window, cx);
    }

    /// Lets the pages of the window ask the user to stay, and leaves when none does.
    pub fn ask_to_leave(&mut self, leaving: Leaving, window: &mut Window, cx: &mut Context<Self>) {
        let asks_already = self.close_queue.leaving.is_some();
        // The hub waits for the answer of a window that it asked.
        if self.close_queue.leaving != Some(Leaving::Quit) {
            self.close_queue.leaving = Some(leaving);
        }
        let asking = self.close_queue.asking;
        if !asks_already {
            self.close_queue.return_to = self.close_queue.return_to.or(self.active_tab);
            self.close_queue.waiting = self
                .tabs
                .iter()
                .map(|tab| tab.id)
                .filter(|tab| Some(*tab) != asking)
                .collect();
        }
        if let Some(asking) = asking {
            self.activate_tab(asking, window, cx);
            self.show_window_that_asks(asking, window, cx);
        }
        self.ask_next_tab_to_close(window, cx);
    }

    /// The pages of this window agreed that the app quits, but some changed while other windows asked. Those ask again.
    /// Returns `false` when there are none.
    pub fn ask_changed_pages_to_quit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let changed = self.pages_that_changed();
        if changed.is_empty() {
            return false;
        }
        self.close_queue.leaving = Some(Leaving::Quit);
        self.close_queue.return_to = self.close_queue.return_to.or(self.active_tab);
        self.close_queue.waiting = changed;
        self.ask_next_tab_to_close(window, cx);
        true
    }

    pub fn waits_for_a_page_to_agree(&self) -> bool {
        self.close_queue.asking.is_some()
    }

    fn pages_that_changed(&self) -> VecDeque<TabId> {
        let Some(engine) = &self.engine else {
            return VecDeque::new();
        };
        self.tabs
            .iter()
            .filter(|tab| tab.may_have_a_question() && !engine.still_agrees_to_close(tab.id))
            .map(|tab| tab.id)
            .collect()
    }

    /// The user can quit from another window or another app, and then has to see the question.
    pub(in crate::browser) fn show_window_that_asks(
        &self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_queue.leaving.is_some()
            && self.close_queue.asking == Some(tab)
            && self
                .tabs
                .iter()
                .any(|shown| shown.id == tab && asks_to_stay(shown.dialog.as_ref()))
        {
            cx.activate(true);
            window.activate_window();
        }
    }

    fn page_may_ask_to_stay(&self, tab: TabId) -> bool {
        self.tabs
            .iter()
            .find(|candidate| candidate.id == tab)
            .is_some_and(Tab::may_have_a_question)
            && self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.may_ask_before_closing(tab))
    }

    fn ask_next_tab_to_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.close_queue.asking.is_none()
            && let Some(tab) = self.close_queue.waiting.pop_front()
        {
            if !self.page_may_ask_to_stay(tab) {
                if self.close_queue.leaving.is_none() {
                    self.close_tab_without_asking(tab, window, cx);
                }
                continue;
            }
            if self.close_queue.leaving.is_none()
                && let Some(shown) = self.active_tab
                && shown != tab
                && self.close_queue.asked != Some(shown)
                && !self.close_queue.waiting.contains(&shown)
            {
                self.close_queue.return_to = Some(shown);
            }
            self.close_queue.asking = Some(tab);
            self.close_queue.asked = Some(tab);
            self.activate_tab(tab, window, cx);
            // The engine asks nothing while another dialog of the page is open.
            let asks_already = self
                .tab_mut(tab)
                .is_some_and(|tab| asks_to_stay(tab.dialog.as_ref()));
            if asks_already {
                self.show_window_that_asks(tab, window, cx);
            } else {
                self.close_page_dialog(tab, false, window, cx);
            }
            if let Some(engine) = &self.engine {
                engine.ask_to_close_tab(tab);
            }
        }
        if self.close_queue.asking.is_none() {
            // The first check of the pages was just now, unless the user had to answer one since.
            if self.close_queue.leaving.is_some() && self.close_queue.asked.is_some() {
                self.close_queue.waiting = self.pages_that_changed();
                if !self.close_queue.waiting.is_empty() {
                    return self.ask_next_tab_to_close(window, cx);
                }
            }
            let done = std::mem::take(&mut self.close_queue);
            if let Some(leaving) = done.leaving {
                self.leave(leaving, done.return_to, window, cx);
            }
        }
    }

    fn leave(
        &mut self,
        leaving: Leaving,
        return_to: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The window comes back with the tab that the user had in front, not with the one that asked last.
        if let Some(tab) = return_to.filter(|tab| self.tab_index(*tab).is_some()) {
            self.activate_tab(tab, window, cx);
        }
        match leaving {
            Leaving::CloseWindow => window.remove_window(),
            Leaving::Quit => self.answer_quit(true, cx),
        }
    }

    fn answer_quit(&self, may_quit: bool, cx: &mut Context<Self>) {
        let id = self.window_id;
        cx.defer(move |cx| Hub::window_answered_quit(id, may_quit, cx));
    }

    pub(in crate::browser) fn close_answered(
        &mut self,
        tab: TabId,
        may_close: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_queue.asking != Some(tab) {
            return;
        }
        self.close_queue.asking = None;
        if let Some(leaving) = self.close_queue.leaving {
            if !may_close {
                self.close_queue = CloseQueue::default();
                if leaving == Leaving::Quit {
                    self.answer_quit(false, cx);
                }
                return;
            }
        } else if may_close {
            if self.active_tab == Some(tab)
                && let Some(return_to) = self.close_queue.return_to
                && self.tab_index(return_to).is_some()
            {
                self.activate_tab(return_to, window, cx);
            }
            self.close_tab_without_asking(tab, window, cx);
        }
        self.ask_next_tab_to_close(window, cx);
    }

    /// The tab closed, or moved to another window. The engine's answer for it then no longer comes here.
    pub(in crate::browser) fn forget_tab_to_close(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_queue.waiting.retain(|waiting| *waiting != tab);
        if self.close_queue.asking == Some(tab) {
            self.close_queue.asking = None;
            self.ask_next_tab_to_close(window, cx);
        }
    }
}

fn asks_to_stay(dialog: Option<&PageDialog>) -> bool {
    matches!(
        dialog,
        Some(PageDialog::Message {
            kind: DialogKind::BeforeUnload,
            ..
        })
    )
}
