use gpui::{App, KeyBinding};

use crate::{
    Quit,
    browser::{
        self, CloseTab, Copy, Cut, DeleteSuggestion, FindInPage, FindNext, FindPrevious,
        FocusLocation, GoBack, GoForward, Minimize, NewPrivateWindow, NewTab, NewWindow, NextTab,
        OpenDevTools, OpenSettings, Paste, PreviousTab, Redo, Reload, ReopenClosedTab, ResetZoom,
        SelectAll, SelectTheme, ShowDownloads, ShowHistory, Stop, TakeScreenshot, ToggleBookmark,
        ToggleBookmarksBar, ToggleReaderView, ToggleSidebar, ToggleSplitView, ToggleTabView, Undo,
        ViewSource, ZoomIn, ZoomOut,
    },
};

type Binding = (&'static str, Box<dyn gpui::Action>);

fn browser_bindings(is_mac: bool) -> Vec<Binding> {
    // `secondary` is Command on macOS and Control elsewhere.
    let mut bindings: Vec<Binding> = vec![
        ("secondary-q", Box::new(Quit)),
        ("secondary-t", Box::new(NewTab)),
        ("secondary-n", Box::new(NewWindow)),
        ("secondary-shift-p", Box::new(NewPrivateWindow)),
        ("secondary-w", Box::new(CloseTab)),
        ("secondary-l", Box::new(FocusLocation)),
        ("secondary-r", Box::new(Reload)),
        ("secondary-shift-r", Box::new(browser::ReloadWithoutCache)),
        ("secondary-.", Box::new(Stop)),
        ("secondary-[", Box::new(GoBack)),
        ("secondary-]", Box::new(GoForward)),
        ("secondary-=", Box::new(ZoomIn)),
        ("secondary-+", Box::new(ZoomIn)),
        ("secondary--", Box::new(ZoomOut)),
        ("secondary-0", Box::new(ResetZoom)),
        ("ctrl-tab", Box::new(NextTab)),
        ("secondary-shift-]", Box::new(NextTab)),
        ("ctrl-shift-tab", Box::new(PreviousTab)),
        ("secondary-shift-[", Box::new(PreviousTab)),
        ("secondary-alt-s", Box::new(ToggleSidebar)),
        ("secondary-shift-a", Box::new(ToggleTabView)),
        ("secondary-d", Box::new(ToggleBookmark)),
        ("secondary-shift-b", Box::new(ToggleBookmarksBar)),
        ("secondary-alt-r", Box::new(ToggleReaderView)),
        ("secondary-x", Box::new(Cut)),
        ("secondary-c", Box::new(Copy)),
        ("secondary-v", Box::new(Paste)),
        ("secondary-a", Box::new(SelectAll)),
        ("secondary-z", Box::new(Undo)),
        ("secondary-shift-z", Box::new(Redo)),
        ("secondary-m", Box::new(Minimize)),
        ("secondary-,", Box::new(OpenSettings)),
        ("secondary-y", Box::new(ShowHistory)),
        ("secondary-k secondary-t", Box::new(SelectTheme)),
        ("secondary-f", Box::new(FindInPage)),
        ("secondary-g", Box::new(FindNext)),
        ("secondary-shift-g", Box::new(FindPrevious)),
        ("secondary-shift-j", Box::new(ShowDownloads)),
        ("secondary-shift-s", Box::new(TakeScreenshot)),
        ("secondary-shift-t", Box::new(ReopenClosedTab)),
        ("secondary-1", Box::new(browser::SelectTab1)),
        ("secondary-2", Box::new(browser::SelectTab2)),
        ("secondary-3", Box::new(browser::SelectTab3)),
        ("secondary-4", Box::new(browser::SelectTab4)),
        ("secondary-5", Box::new(browser::SelectTab5)),
        ("secondary-6", Box::new(browser::SelectTab6)),
        ("secondary-7", Box::new(browser::SelectTab7)),
        ("secondary-8", Box::new(browser::SelectTab8)),
        ("secondary-9", Box::new(browser::SelectLastTab)),
        ("secondary-\\", Box::new(ToggleSplitView)),
        ("secondary-alt-u", Box::new(ViewSource)),
        ("secondary-alt-i", Box::new(OpenDevTools)),
    ];
    if !is_mac {
        bindings.extend([
            ("alt-left", Box::new(GoBack) as Box<dyn gpui::Action>),
            ("alt-right", Box::new(GoForward)),
            ("ctrl-shift-i", Box::new(OpenDevTools)),
            ("f5", Box::new(Reload)),
            ("ctrl-f5", Box::new(browser::ReloadWithoutCache)),
            ("f11", Box::new(browser::ToggleFullScreen)),
            // The other browsers have these keys on Windows and Linux.
            ("f3", Box::new(FindNext)),
            ("shift-f3", Box::new(FindPrevious)),
            ("f6", Box::new(FocusLocation)),
            ("alt-d", Box::new(FocusLocation)),
            ("f12", Box::new(OpenDevTools)),
            ("ctrl-h", Box::new(ShowHistory)),
            ("ctrl-j", Box::new(ShowDownloads)),
            ("ctrl-u", Box::new(ViewSource)),
            ("ctrl-f4", Box::new(CloseTab)),
            ("ctrl-pageup", Box::new(PreviousTab)),
            ("ctrl-pagedown", Box::new(NextTab)),
        ]);
    } else {
        bindings.push(("ctrl-cmd-f", Box::new(browser::ToggleFullScreen)));
    }
    bindings
}

fn is_mac(cx: &App) -> bool {
    cx.platform_info().os == gpui::OperatingSystem::Mac
}

pub(super) fn bind_keys(cx: &mut App) {
    let bindings: Vec<KeyBinding> = browser_bindings(is_mac(cx))
        .into_iter()
        .map(|(keys, action)| {
            KeyBinding::load(keys, action, None, false, None, cx)
                .unwrap_or_else(|error| panic!("{keys} is no keystroke: {error:?}"))
        })
        .collect();
    cx.bind_keys(bindings);
    cx.bind_keys([KeyBinding::new(
        "shift-delete",
        DeleteSuggestion,
        Some("LocationBar > Input"),
    )]);
}

/// The browser's shortcuts, written as in an extension's manifest. The browser takes these keys before a page or an
/// extension gets them, so an extension that got one of them by default would have a shortcut that does nothing.
pub(super) fn shortcuts_kept_from_extensions(cx: &App) -> Vec<String> {
    let is_mac = is_mac(cx);
    browser_bindings(is_mac)
        .iter()
        // The first keystroke of a sequence already waits for the next one.
        .filter_map(|(keys, _)| extension_shortcut(keys.split(' ').next()?, is_mac))
        .collect()
}

/// Returns `None` for a key that no extension can ask for, such as Tab.
fn extension_shortcut(keystroke: &str, is_mac: bool) -> Option<String> {
    let mut modifiers = Vec::new();
    let mut key = keystroke;
    while let Some((modifier, rest)) = key.split_once('-') {
        modifiers.push(match modifier {
            // Extensions call the Command key Ctrl on macOS.
            "secondary" | "cmd" => "Ctrl",
            "ctrl" if is_mac => "MacCtrl",
            "ctrl" => "Ctrl",
            "alt" => "Alt",
            "shift" => "Shift",
            _ => break,
        });
        key = rest;
    }
    let key = match key {
        "," => "Comma".to_owned(),
        "." => "Period".to_owned(),
        "left" => "Left".to_owned(),
        "right" => "Right".to_owned(),
        "pageup" => "PageUp".to_owned(),
        "pagedown" => "PageDown".to_owned(),
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => key.to_uppercase(),
        _ if key
            .strip_prefix('f')
            .is_some_and(|number| number.parse::<u8>().is_ok()) =>
        {
            key.to_uppercase()
        }
        _ => return None,
    };
    modifiers.push(&key);
    Some(modifiers.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keystroke_is_written_as_in_an_extensions_manifest() {
        for (keystroke, on_mac, elsewhere) in [
            ("secondary-t", Some("Ctrl+T"), Some("Ctrl+T")),
            (
                "secondary-shift-t",
                Some("Ctrl+Shift+T"),
                Some("Ctrl+Shift+T"),
            ),
            ("secondary-,", Some("Ctrl+Comma"), Some("Ctrl+Comma")),
            ("secondary-1", Some("Ctrl+1"), Some("Ctrl+1")),
            ("alt-left", Some("Alt+Left"), Some("Alt+Left")),
            ("f11", Some("F11"), Some("F11")),
            ("ctrl-pageup", Some("MacCtrl+PageUp"), Some("Ctrl+PageUp")),
            ("ctrl-tab", None, None),
            ("secondary--", None, None),
        ] {
            assert_eq!(
                extension_shortcut(keystroke, true).as_deref(),
                on_mac,
                "{keystroke} on macOS"
            );
            assert_eq!(
                extension_shortcut(keystroke, false).as_deref(),
                elsewhere,
                "{keystroke} elsewhere"
            );
        }
        assert_eq!(
            extension_shortcut("ctrl-cmd-f", true).as_deref(),
            Some("MacCtrl+Ctrl+F")
        );
    }
}
