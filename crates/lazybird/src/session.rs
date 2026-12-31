use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{
    engine::{TabId, WindowId},
    profile::{load_json, profile_directory, replace_file},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub windows: Vec<SessionWindow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionWindow {
    pub tabs: Vec<SessionTab>,
    pub groups: Vec<SessionGroup>,
    /// The index of the active tab in `tabs`.
    pub active: Option<usize>,
    /// The window's ID in the engine, which keeps what extensions stored on a closed window under it. It is not saved: the
    /// engine forgets it when it quits.
    #[serde(skip)]
    pub engine_window: Option<WindowId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionTab {
    /// An empty URL means the new tab page.
    pub url: String,
    pub title: String,
    pub pinned: bool,
    /// The `id` of the tab's group in the window's `groups`.
    pub group: Option<u64>,
    /// The engine keeps the tab's back and forward history in the profile under this key. A private tab has none.
    pub history_key: Option<u64>,
    /// The tab's ID in the engine, which keeps the history of a closed tab under it. It is not saved: the engine
    /// forgets the history when it quits.
    #[serde(skip)]
    pub engine_tab: Option<TabId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionGroup {
    pub id: u64,
    pub name: String,
    /// The name of the group's color, as `GroupColor::name` gives it.
    pub color: String,
    pub collapsed: bool,
}

fn path() -> Option<PathBuf> {
    profile_directory()
        .ok()
        .map(|directory| directory.join("lazybird-session.json"))
}

/// A key for the history of a new tab, below 2^63. Each `RandomState` has its own random keys.
pub fn new_history_key() -> u64 {
    use std::hash::{BuildHasher as _, Hasher as _};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    hasher.finish() >> 1
}

impl SessionWindow {
    pub fn history_keys(&self) -> impl Iterator<Item = u64> + '_ {
        self.tabs.iter().filter_map(|tab| tab.history_key)
    }
}

impl Session {
    pub fn load() -> Option<Self> {
        load_json(&path()?)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// The JSON must come from `to_json`.
    pub fn save_json(json: &str) {
        let Some(path) = path() else {
            return;
        };
        if let Err(error) = replace_file(&path, json.as_bytes()) {
            log::error!("Unable to save {}: {error}", path.display());
        }
    }

    /// Pinned tabs open again even when the rest of the session does not.
    pub fn pinned_tabs(&self) -> Vec<SessionTab> {
        self.windows
            .iter()
            .flat_map(|window| window.tabs.iter())
            .filter(|tab| tab.pinned)
            .map(|tab| SessionTab {
                group: None,
                ..tab.clone()
            })
            .collect()
    }
}

impl SessionWindow {
    pub fn of_tabs(tabs: Vec<SessionTab>) -> Self {
        Self {
            active: tabs.len().checked_sub(1),
            tabs,
            groups: Vec::new(),
            engine_window: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_tabs_come_from_every_window_without_their_groups() {
        let tab = |url: &str, pinned| SessionTab {
            url: url.into(),
            title: String::new(),
            pinned,
            group: Some(1),
            ..Default::default()
        };
        let session = Session {
            windows: vec![
                SessionWindow::of_tabs(vec![tab("a", true), tab("b", false)]),
                SessionWindow::of_tabs(vec![tab("c", true)]),
            ],
        };
        let pinned = session.pinned_tabs();
        assert_eq!(
            pinned
                .iter()
                .map(|tab| tab.url.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert!(pinned.iter().all(|tab| tab.group.is_none()));
    }

    #[test]
    fn a_session_survives_json() {
        let session = Session {
            windows: vec![SessionWindow {
                tabs: vec![SessionTab {
                    url: "https://ladybird.org/".into(),
                    title: "Ladybird".into(),
                    pinned: false,
                    group: Some(3),
                    ..Default::default()
                }],
                groups: vec![SessionGroup {
                    id: 3,
                    name: "Work".into(),
                    color: "Blue".into(),
                    collapsed: true,
                }],
                active: Some(0),
                engine_window: None,
            }],
        };
        let json = session.to_json();
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap(), session);
    }
}
