//! Words in the interface that differ between macOS and other systems.

/// Names the key that key bindings write as `secondary`, before the rest of a shortcut.
pub const SECONDARY_KEY: &str = std::cfg_select! {
    target_os = "macos" => "⌘",
    _ => "Ctrl+",
};

pub const SHOW_IN_FILE_MANAGER: &str = std::cfg_select! {
    target_os = "macos" => "Show in Finder",
    _ => "Show in Folder",
};
