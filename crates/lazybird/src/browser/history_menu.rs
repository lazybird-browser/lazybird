//! A right click on the back or forward button lists the pages that the tab can go to in that direction. A click that
//! asks for a new tab opens the nearest of them there.

use gpui::{Context, Pixels, Point, Window};

use super::{
    Browser, ShowHistory,
    page_popups::{Entry, Handler, chosen_for_new_tab},
    tabs::on_browser,
};
use crate::engine::{SessionHistoryEntry, TabId};

/// Waits for the engine's list of pages.
pub(super) struct HistoryRequest {
    tab: TabId,
    back: bool,
    answer: HistoryAnswer,
}

enum HistoryAnswer {
    MenuAt(Point<Pixels>),
    NearestInNewTab,
}

impl Browser {
    pub(super) fn request_history_menu(&mut self, back: bool, position: Point<Pixels>) {
        self.request_history(back, HistoryAnswer::MenuAt(position));
    }

    pub(super) fn open_history_neighbor_in_new_tab(&mut self, back: bool) {
        self.request_history(back, HistoryAnswer::NearestInNewTab);
    }

    fn request_history(&mut self, back: bool, answer: HistoryAnswer) {
        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) else {
            return;
        };
        engine.query_session_history(tab, back);
        self.history_request = Some(HistoryRequest { tab, back, answer });
    }

    pub(super) fn session_history_arrived(
        &mut self,
        tab: TabId,
        back: bool,
        entries: Vec<SessionHistoryEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.history_request.take_if(|request| {
            request.tab == tab && request.back == back && self.active_tab == Some(tab)
        }) else {
            return;
        };
        // The nearest page comes first.
        let Some(nearest) = entries.first() else {
            return;
        };
        let position = match request.answer {
            HistoryAnswer::MenuAt(position) => position,
            HistoryAnswer::NearestInNewTab => {
                self.open_tab_beside(tab, &nearest.url, window, cx);
                return;
            }
        };
        let browser = cx.entity().downgrade();
        let mut menu: Vec<Entry> = entries
            .into_iter()
            .map(|entry| {
                let step = entry.step;
                let url = entry.url.clone();
                let go: Handler = on_browser(&browser, move |this, window, cx| {
                    if chosen_for_new_tab(window, cx) {
                        this.open_tab_beside(tab, &url, window, cx);
                    } else if let Some(engine) = &this.engine {
                        engine.go_to_history_step(tab, step);
                    }
                });
                Entry::item(entry.title.unwrap_or(entry.url), go)
            })
            .collect();
        menu.push(Entry::Separator);
        menu.push(
            Entry::item(
                "Show Full History",
                on_browser(&browser, |this, window, cx| {
                    this.show_history(&ShowHistory, window, cx)
                }),
            )
            .shortcut(ShowHistory),
        );
        self.show_chrome_menu_at_pointer(menu, position, window, cx);
    }
}
