//! Closing the tabs that the user asked to close. A page can ask whether to leave it, as when the user would lose what
//! they typed. The tabs with such pages show and ask one after another, since a page asks only in the tab that shows.
//! The other tabs close at once.

use std::collections::VecDeque;

use gpui::{Context, Window};

use crate::{
    browser::{Browser, prompts::dialogs::PageDialog},
    engine::{DialogKind, TabId},
};

#[derive(Default)]
pub(in crate::browser) struct CloseQueue {
    /// The engine asks the page of this tab, and answers with `EngineEvent::CloseAnswered`.
    asking: Option<TabId>,
    /// The tab asked last, which still shows when the user chose to stay on its page.
    asked: Option<TabId>,
    waiting: VecDeque<TabId>,
    /// The tab that showed before the browser showed a tab to ask in it. It shows again when that tab closes.
    return_to: Option<TabId>,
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

    fn page_may_ask_to_stay(&self, tab: TabId) -> bool {
        self.tabs
            .iter()
            .find(|candidate| candidate.id == tab)
            .is_some_and(|tab| !tab.unloaded && tab.crash.is_none())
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
                self.close_tab_without_asking(tab, window, cx);
                continue;
            }
            if let Some(shown) = self.active_tab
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
            let asks_already = self.tab_mut(tab).is_some_and(|tab| {
                matches!(
                    tab.dialog,
                    Some(PageDialog::Message {
                        kind: DialogKind::BeforeUnload,
                        ..
                    })
                )
            });
            if !asks_already {
                self.close_page_dialog(tab, false, window, cx);
            }
            if let Some(engine) = &self.engine {
                engine.ask_to_close_tab(tab);
            }
        }
        if self.close_queue.asking.is_none() {
            self.close_queue = CloseQueue::default();
        }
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
        if may_close {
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
