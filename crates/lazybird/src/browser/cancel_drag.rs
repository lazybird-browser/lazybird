use gpui::{Context, Subscription, Window};

use super::Browser;

impl Browser {
    /// Esc cancels the drag of a tab or a bookmark before anything else takes the key, wherever the keyboard is.
    pub(super) fn cancel_drag_on_escape(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let browser = cx.entity().downgrade();
        let own_window = window.window_handle();
        cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key != "escape"
                || window.window_handle() != own_window
                || !cx.has_active_drag()
            {
                return;
            }
            let was_dragged = browser
                .update(cx, |this, cx| {
                    let bookmark = this.forget_bookmark_drag();
                    let tab = this.forget_tab_drag(cx);
                    bookmark || tab
                })
                .unwrap_or(false);
            if was_dragged && cx.stop_active_drag(window) {
                cx.stop_propagation();
            }
        })
    }
}
