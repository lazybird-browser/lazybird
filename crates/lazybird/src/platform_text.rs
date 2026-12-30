//! Words in the interface that differ between macOS and other systems.

/// Names the key that key bindings write as `secondary`, before the rest of a shortcut.
pub const SECONDARY_KEY: &str = std::cfg_select! {
    target_os = "macos" => "⌘",
    _ => "Ctrl+",
};

/// Names the keys that key bindings write as `secondary-alt`, before the rest of a shortcut.
pub const SECONDARY_ALT_KEYS: &str = std::cfg_select! {
    target_os = "macos" => "⌥⌘",
    _ => "Ctrl+Alt+",
};

pub const SHOW_IN_FILE_MANAGER: &str = std::cfg_select! {
    target_os = "macos" => "Show in Finder",
    windows => "Show in File Explorer",
    _ => "Show in Folder",
};
