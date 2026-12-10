//! The browser's windows and their tabs, kept as JSON in the profile directory so that they open again when the
//! browser starts.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::engine::profile_directory;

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
    /// The place of the active tab in `tabs`.
    pub active: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionTab {
    /// The tab's page, or nothing for the new tab page.
    pub url: String,
    pub title: String,
    pub pinned: bool,
    /// The `id` of the tab's group among the window's `groups`.
    pub group: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionGroup {
    pub id: u64,
    pub name: String,
    /// The name of the group's color, as `GroupColor::name` says it.
    pub color: String,
    pub collapsed: bool,
}

fn path() -> Option<PathBuf> {
    profile_directory()
        .ok()
        .map(|directory| directory.join("zadybird-session.json"))
}

impl Session {
    /// The session that was saved last, if one was.
    pub fn load() -> Option<Self> {
        let path = path()?;
        let contents = std::fs::read_to_string(&path).ok()?;
        serde_json::from_str(&contents)
            .inspect_err(|error| log::warn!("Ignoring {}: {error}", path.display()))
            .ok()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Saves the session as `to_json` gave it.
    pub fn save_json(json: &str) {
        let Some(path) = path() else {
            return;
        };
        if let Err(error) = std::fs::write(&path, json) {
            log::error!("Unable to save {}: {error}", path.display());
        }
    }

    /// The pinned tabs of every window, which open again even when the rest of the session does not.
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
    /// A window of these tabs, with the last one active.
    pub fn of_tabs(tabs: Vec<SessionTab>) -> Self {
        Self {
            active: tabs.len().checked_sub(1),
            tabs,
            groups: Vec::new(),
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
                }],
                groups: vec![SessionGroup {
                    id: 3,
                    name: "Work".into(),
                    color: "Blue".into(),
                    collapsed: true,
                }],
                active: Some(0),
            }],
        };
        let json = session.to_json();
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap(), session);
    }
}
