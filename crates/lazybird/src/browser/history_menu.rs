//! A right click on the back or forward button lists the pages that the tab can go to in that direction.

use gpui::{Context, Pixels, Point, Window};

use super::{
    Browser, ShowHistory,
    page_popups::{Entry, Handler},
    tabs::on_browser,
};
use crate::engine::{SessionHistoryEntry, TabId};

/// The menu waits for the engine's list of pages.
pub(super) struct HistoryMenuRequest {
    tab: TabId,
    back: bool,
    position: Point<Pixels>,
}

impl Browser {
    pub(super) fn request_history_menu(&mut self, back: bool, position: Point<Pixels>) {
        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) else {
            return;
        };
        engine.query_session_history(tab, back);
        self.history_menu_request = Some(HistoryMenuRequest {
            tab,
            back,
            position,
        });
    }

    pub(super) fn show_history_menu(
        &mut self,
        tab: TabId,
        back: bool,
        entries: Vec<SessionHistoryEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.history_menu_request.take_if(|request| {
            request.tab == tab && request.back == back && self.active_tab == Some(tab)
        }) else {
            return;
        };
        if entries.is_empty() {
            return;
        }
        let browser = cx.entity().downgrade();
        let mut menu: Vec<Entry> = entries
            .into_iter()
            .map(|entry| {
                let step = entry.step;
                let go: Handler = on_browser(&browser, move |this, _, _| {
                    if let Some(engine) = &this.engine {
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
        self.show_chrome_menu_at_pointer(menu, request.position, window, cx);
    }
}
