use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::profile::{load_json, profile_directory, save_json};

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

    /// The most sites that the new tab page shows. `None` means [`DEFAULT_TOP_SITE_COUNT`].
    pub top_site_count: Option<usize>,
    /// The hosts of the sites that the user removed from the new tab page. Their history stays.
    pub removed_top_sites: Vec<String>,
    pub edited_top_sites: Vec<EditedTopSite>,
    /// From 0 to 1. `None` means [`DEFAULT_NEW_TAB_PAGE_OPACITY`].
    pub new_tab_page_opacity: Option<f32>,
    /// Ladybird's own defaults are horizontal tabs and no session restore. The flag is true after the browser gave the
    /// profile Lazybird's defaults, so that it never overrides what the user chose since.
    pub tab_defaults_applied: bool,
    /// The newer version that the user saw in the toolbar. The toolbar doesn't show it again.
    pub dismissed_update: Option<String>,
    /// A state without a file, for example the state of a test, saves nothing.
    #[serde(skip)]
    path: Option<PathBuf>,
}

/// A site of the new tab page whose name or URL the user changed. It keeps its place, whatever the user visits most.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditedTopSite {
    pub position: usize,
    /// The host of the most visited site that was in this place, which does not come back in another place.
    pub replaced_site: String,
    pub url: String,
    /// The host of `url`. It is empty when the URL has none.
    pub site_key: String,
    pub title: String,
    /// The last favicon of the page, in Base64. It stays when the user clears the history, as that of a bookmark does.
    pub favicon_png: Option<String>,
}

/// The numbers of sites that the user can choose for the new tab page. With 0, it shows none.
pub const TOP_SITE_COUNTS: [usize; 4] = [0, 4, 8, 12];
const DEFAULT_TOP_SITE_COUNT: usize = 8;

pub const DEFAULT_NEW_TAB_PAGE_OPACITY: f32 = 0.6;

fn path() -> Option<PathBuf> {
    profile_directory()
        .ok()
        .map(|directory| directory.join("lazybird-ui.json"))
}

impl UiState {
    pub fn top_site_count(&self) -> usize {
        self.top_site_count
            .filter(|count| TOP_SITE_COUNTS.contains(count))
            .unwrap_or(DEFAULT_TOP_SITE_COUNT)
    }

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
        let state = load_json(&path).unwrap_or_default();
        Self {
            path: Some(path),
            ..state
        }
    }

    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Err(error) = save_json(path, self) {
            log::error!("Unable to save {}: {error}", path.display());
        }
    }
}
