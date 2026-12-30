//! The buttons that minimize, maximize and close the window. macOS and Linux draw their own. On Windows, a window without a
//! title bar has none, so the browser draws them at the right end of its top row.

use gpui::{AnyElement, MouseButton, Window, WindowControlArea, div, prelude::*, px, rgb};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use super::{Browser, move_window};
use crate::theme::Theme;

/// As wide as in Windows' own title bars.
const BUTTON_WIDTH: f32 = 46.;
const TITLE_BAR_HEIGHT: f32 = 32.;
/// The close button is red under the pointer in every theme, as in Windows' own title bars.
const CLOSE_HOVER: u32 = 0xc42b1c;

impl Browser {
    /// A window in full screen has no buttons.
    pub(super) fn shows_window_controls(&self, window: &Window) -> bool {
        self.draws_window_controls && !window.is_fullscreen()
    }

    /// The buttons fill the height of the row that they end.
    pub(super) fn render_window_controls(
        &self,
        theme: Theme,
        window: &Window,
    ) -> Option<AnyElement> {
        if !self.shows_window_controls(window) {
            return None;
        }
        let maximize = if window.is_maximized() {
            IconName::WindowRestore
        } else {
            IconName::WindowMaximize
        };
        let buttons = [
            (
                "window-minimize",
                IconName::WindowMinimize,
                WindowControlArea::Min,
            ),
            ("window-maximize", maximize, WindowControlArea::Max),
            (
                "window-close",
                IconName::WindowClose,
                WindowControlArea::Close,
            ),
        ];
        Some(
            div()
                .flex_none()
                .h_full()
                .flex()
                .children(buttons.map(|(id, icon, area)| {
                    div()
                        .id(id)
                        .debug_selector(move || id.into())
                        .w(px(BUTTON_WIDTH))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme.text)
                        .hover(|this| {
                            if area == WindowControlArea::Close {
                                this.bg(rgb(CLOSE_HOVER)).text_color(gpui::white())
                            } else {
                                this.bg(theme.hover)
                            }
                        })
                        // Windows itself acts on a click here, and shows its layouts over the maximize button.
                        .window_control_area(area)
                        // `move_window` leaves a press alone that is taken. Stopping the event instead would also
                        // keep it from Windows.
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .child(Icon::new(icon).size(px(14.)))
                }))
                .into_any_element(),
        )
    }

    /// While the sidebar holds the toolbar, the window has no row across its top that could end in the buttons. So the
    /// page gets a thin one.
    pub(super) fn render_title_bar_over_page(
        &self,
        theme: Theme,
        window: &Window,
    ) -> Option<AnyElement> {
        if !self.toolbar_in_sidebar() {
            return None;
        }
        let controls = self.render_window_controls(theme, window)?;
        Some(
            div()
                .id("title-bar-over-page")
                .debug_selector(|| "title-bar-over-page".into())
                .flex_none()
                .w_full()
                .h(px(TITLE_BAR_HEIGHT))
                .flex()
                .justify_end()
                .bg(theme.chrome)
                .on_mouse_down(MouseButton::Left, move_window)
                .child(controls)
                .into_any_element(),
        )
    }
}
