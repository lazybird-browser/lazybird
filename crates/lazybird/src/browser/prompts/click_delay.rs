use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{Context, Task};

use crate::browser::Browser;

/// A prompt ignores clicks for this time after it shows. So a click meant for the page, or for the prompt before it,
/// cannot answer it.
const CLICK_DELAY: Duration = Duration::from_millis(500);

/// Dropping it cancels the redraw at the end of the delay, so the prompt keeps it for as long as it shows.
pub(in crate::browser) struct ClickDelay {
    is_over: Rc<Cell<bool>>,
    _timer: Task<()>,
}

impl ClickDelay {
    pub(in crate::browser) fn start(cx: &mut Context<Browser>) -> Self {
        let is_over = Rc::new(Cell::new(false));
        let timer = cx.spawn({
            let is_over = is_over.clone();
            async move |this, cx| {
                cx.background_executor().timer(CLICK_DELAY).await;
                is_over.set(true);
                // The buttons that take clicks now look different.
                this.update(cx, |_, cx| cx.notify()).ok();
            }
        });
        Self {
            is_over,
            _timer: timer,
        }
    }

    pub(in crate::browser) fn is_over(&self) -> bool {
        self.is_over.get()
    }
}
