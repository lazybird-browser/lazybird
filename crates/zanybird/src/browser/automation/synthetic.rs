//! Outside macOS, the input goes to the GPUI window, as the events of the display server do.

use std::time::Duration;

use gpui::{
    App, AppContext as _, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, Window, px, size,
};

use super::MouseEventKind;
use crate::hub::Hub;

/// `position` is in points, from the top left of the window's content.
pub fn post_mouse(
    window: &mut Window,
    cx: &mut App,
    kind: MouseEventKind,
    position: Point<Pixels>,
    click_count: usize,
    modifiers: Modifiers,
) -> Result<(), String> {
    let down = |button| {
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        })
    };
    let up = |button| {
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        })
    };
    let event = match kind {
        MouseEventKind::LeftDown => down(MouseButton::Left),
        MouseEventKind::LeftUp => up(MouseButton::Left),
        MouseEventKind::RightDown => down(MouseButton::Right),
        MouseEventKind::RightUp => up(MouseButton::Right),
        MouseEventKind::LeftDragged => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers,
        }),
    };
    window.dispatch_event(event, cx);
    Ok(())
}

pub fn capture(_: &Window, _: &str) -> Result<(usize, usize), String> {
    Err("screenshots of the window work only on macOS so far".into())
}

/// Resizes the focused window in steps, one frame apart.
pub async fn resize(width: f64, height: f64, steps: u64, cx: &mut AsyncApp) -> Result<(), String> {
    let handle = cx
        .update(|cx| Hub::global(cx).focused_window())
        .ok_or("no browser window is open")?;
    let start = cx
        .update_window(handle.into(), |_, window, _| window.bounds().size)
        .map_err(|error| format!("{error:#}"))?;
    for step in 1..=steps {
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
        let t = step as f32 / steps as f32;
        let width = start.width.as_f32() + (width as f32 - start.width.as_f32()) * t;
        let height = start.height.as_f32() + (height as f32 - start.height.as_f32()) * t;
        cx.update_window(handle.into(), |_, window, _| {
            window.resize(size(px(width), px(height)))
        })
        .map_err(|error| format!("{error:#}"))?;
    }
    Ok(())
}
