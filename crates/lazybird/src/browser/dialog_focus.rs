//! Tab in a dialog. GPUI knows the tab order of the window, and gpui-component keeps Tab in a dialog only with its
//! `Root`, which this window does not use.

use gpui::{App, Entity, FocusHandle, Focusable as _, KeyDownEvent, Modifiers, Window};
use gpui_component::input::InputState;

/// Moves the keyboard to the next control of the dialog on Tab, and to the previous one on Shift+Tab. The dialog tracks
/// the focus of `dialog`, which contains its controls. The text of one of the `fields` is selected when the keyboard gets
/// there. Returns whether the key was one of these.
pub(super) fn move_focus_on_tab(
    event: &KeyDownEvent,
    dialog: &FocusHandle,
    fields: &[Entity<InputState>],
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let modifiers = event.keystroke.modifiers;
    if event.keystroke.key != "tab" || !modifiers.is_subset_of(&Modifiers::shift()) {
        return false;
    }
    // The tab order also has the controls behind the dialog. So go on until the keyboard is back in the dialog.
    let mut passed = Vec::new();
    loop {
        if modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        if dialog.contains_focused(window, cx) {
            break;
        }
        let focused = window.focused(cx);
        if passed.contains(&focused) {
            // The dialog has no control that Tab can reach.
            window.focus(dialog, cx);
            break;
        }
        passed.push(focused);
    }
    for field in fields {
        if field.focus_handle(cx).is_focused(window) {
            field.update(cx, |field, cx| field.select_all(window, cx));
        }
    }
    cx.stop_propagation();
    true
}
