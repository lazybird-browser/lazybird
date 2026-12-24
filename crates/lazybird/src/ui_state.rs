use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::profile::profile_directory;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    pub sidebar_width: Option<f32>,
    pub sidebar_collapsed: bool,
    /// The width of extensions' sidebars, in points.
    pub extension_sidebar_width: Option<f32>,
    /// The theme names are the names that Zed's settings use.
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
    /// The browser kept the pinned tabs here before it kept sessions.
    pub pinned_tabs: Vec<String>,

    pub hide_top_sites: bool,
    /// The hosts of the sites that the user removed from the new tab page. Their history stays.
    pub removed_top_sites: Vec<String>,
    /// From 0 to 1. `None` means [`DEFAULT_NEW_TAB_PAGE_OPACITY`].
    pub new_tab_page_opacity: Option<f32>,
    /// This file kept the sidebar's state before the settings did. The flag is true after the state moved to the
    /// settings.
    pub tab_settings_migrated: bool,
    /// The settings do not restore the previous session by default. The flag is true after the browser told the
    /// settings to restore it.
    pub session_restore_migrated: bool,
    /// The newer version that the user saw in the toolbar. The toolbar doesn't show it again.
    pub dismissed_update: Option<String>,
    /// Lazybird ran with this profile before it had the welcome screen, so its user chose the settings already. A file
    /// without the field is from that time.
    #[serde(default = "predates_welcome_in_older_files")]
    pub predates_welcome: bool,
    /// A state without a file, for example the state of a test, saves nothing.
    #[serde(skip)]
    path: Option<PathBuf>,
}

pub const DEFAULT_NEW_TAB_PAGE_OPACITY: f32 = 0.6;

fn predates_welcome_in_older_files() -> bool {
    true
}

fn path() -> Option<PathBuf> {
    profile_directory()
        .ok()
        .map(|directory| directory.join("lazybird-ui.json"))
}

impl UiState {
    pub fn new_tab_page_opacity(&self) -> f32 {
        self.new_tab_page_opacity
            .filter(|opacity| opacity.is_finite())
            .unwrap_or(DEFAULT_NEW_TAB_PAGE_OPACITY)
            .clamp(0., 1.)
    }

    pub fn load() -> Self {
        let Some(path) = path() else {
            return Self::default();
        };
        let state = match std::fs::read_to_string(&path) {
            Ok(contents) => serde_json::from_str(&contents).unwrap_or_else(|error| {
                log::warn!("Ignoring {}: {error}", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        Self {
            path: Some(path),
            ..state
        }
    }

    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let result = serde_json::to_string_pretty(self)
            .map_err(std::io::Error::other)
            .and_then(|contents| std::fs::write(path, contents));
        if let Err(error) = result {
            log::error!("Unable to save {}: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::UiState;

    #[test]
    fn only_a_file_from_before_the_welcome_screen_predates_it() {
        let older: UiState = serde_json::from_str("{}").unwrap();
        assert!(older.predates_welcome);
        assert!(!UiState::default().predates_welcome);
        let saved = serde_json::to_string(&UiState::default()).unwrap();
        let newer: UiState = serde_json::from_str(&saved).unwrap();
        assert!(!newer.predates_welcome);
    }
}
