//! What the browser remembers of its own interface from one run to the next, kept as JSON in the profile directory.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::engine::profile_directory;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    pub sidebar_width: Option<f32>,
    pub sidebar_collapsed: bool,
    /// The names of the themes chosen for the light and the dark appearance, as Zed's settings name them.
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
    /// The pages of the pinned tabs, as the browser kept them before it kept sessions.
    pub pinned_tabs: Vec<String>,
    /// Whether the new tab page leaves out the sites the user visits most.
    pub hide_top_sites: bool,
    /// Whether the settings have the sidebar's state, which this file kept before them.
    pub tab_settings_migrated: bool,
    /// Whether the settings were told to restore the previous session, which they do not by default.
    pub session_restore_migrated: bool,
    /// The file that the state came from and is saved to, which a state of no file, as a test's, is not.
    #[serde(skip)]
    path: Option<PathBuf>,
}

fn path() -> Option<PathBuf> {
    profile_directory()
        .ok()
        .map(|directory| directory.join("zadybird-ui.json"))
}

impl UiState {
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
