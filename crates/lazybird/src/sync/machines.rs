//! The tabs that are open on each machine. A machine writes only its own record, so there is nothing to merge.

use std::collections::BTreeMap;

use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};

use super::code::random_bytes;
use crate::session::SessionWindow;

const DAY: i64 = 24 * 60 * 60 * 1000;
/// A machine writes its record again after this time, even if its tabs are the same, to show that it is still in use.
const RENEWAL: i64 = DAY;
/// A machine that was lost or erased never removes its record, so the others do it after this time.
const EXPIRY: i64 = 30 * DAY;

/// By the ID that each machine chose when it connected. Two machines can have the same name.
pub type Machines = BTreeMap<String, Machine>;

/// What a record of the tabs holds, before its encryption.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    /// When the machine wrote the record, in milliseconds since 1970.
    pub updated: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<SyncedGroup>,
    /// The tabs of all windows, except the private ones.
    pub tabs: Vec<SyncedTab>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncedGroup {
    pub name: String,
    /// As `GroupColor::name` gives it.
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncedTab {
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// The index in the machine's `groups`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
}

pub fn new_machine_id() -> String {
    BASE64_URL_SAFE_NO_PAD.encode(random_bytes::<16>())
}

impl Machine {
    pub fn new(name: String, windows: &[SessionWindow], now: i64) -> Self {
        let mut machine = Self {
            name,
            updated: now,
            groups: Vec::new(),
            tabs: Vec::new(),
        };
        for window in windows {
            // The IDs of the groups are only unique in their window.
            let mut indexes = BTreeMap::new();
            for tab in &window.tabs {
                // Another machine cannot open this machine's files, or the pages of its extensions and its browser.
                if !tab.url.starts_with("https://") && !tab.url.starts_with("http://") {
                    continue;
                }
                let group = tab
                    .group
                    .and_then(|id| window.groups.iter().find(|group| group.id == id))
                    .map(|group| {
                        *indexes.entry(group.id).or_insert_with(|| {
                            machine.groups.push(SyncedGroup {
                                name: group.name.clone(),
                                color: group.color.clone(),
                            });
                            machine.groups.len() - 1
                        })
                    });
                machine.tabs.push(SyncedTab {
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    pinned: tab.pinned,
                    group,
                });
            }
        }
        machine
    }

    pub fn group_of(&self, tab: &SyncedTab) -> Option<&SyncedGroup> {
        self.groups.get(tab.group?)
    }

    fn is_current(&self, now: &Self) -> bool {
        now.updated - self.updated < RENEWAL
            && (&self.name, &self.groups, &self.tabs) == (&now.name, &now.groups, &now.tabs)
    }
}

/// Brings `machines` up to date with this machine, and returns the records to push. `None` deletes a record. `this` is
/// `None` while the open tabs are not known.
pub fn update(
    machines: &mut Machines,
    this_id: &str,
    this: Option<Machine>,
    now: i64,
) -> Vec<(String, Option<Machine>)> {
    let expired: Vec<String> = machines
        .iter()
        .filter(|(id, machine)| *id != this_id && now - machine.updated > EXPIRY)
        .map(|(id, _)| id.clone())
        .collect();
    let mut changes = Vec::new();
    for id in expired {
        machines.remove(&id);
        changes.push((id, None));
    }
    if let Some(this) = this
        && !machines
            .get(this_id)
            .is_some_and(|known| known.is_current(&this))
    {
        machines.insert(this_id.to_owned(), this.clone());
        changes.push((this_id.to_owned(), Some(this)));
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{SessionGroup, SessionTab};

    fn tab(url: &str, group: Option<u64>) -> SessionTab {
        SessionTab {
            url: url.into(),
            title: "Page".into(),
            group,
            ..Default::default()
        }
    }

    /// Group 1 has the name. Group 7 has no tabs.
    fn window(name: &str, tabs: Vec<SessionTab>) -> SessionWindow {
        let group = |id, name: &str| SessionGroup {
            id,
            name: name.into(),
            color: "Red".into(),
            collapsed: false,
        };
        SessionWindow {
            groups: vec![group(7, "Empty"), group(1, name)],
            tabs,
            active: None,
            engine_window: None,
        }
    }

    fn machine(updated: i64) -> Machine {
        Machine::new("Laptop".into(), &[], updated)
    }

    #[test]
    fn groups_of_two_windows_with_the_same_id_stay_apart() {
        let windows = [
            window("Work", vec![tab("https://a.example/", Some(1))]),
            window(
                "Home",
                vec![
                    tab("https://b.example/", Some(1)),
                    tab("https://c.example/", None),
                ],
            ),
        ];
        let machine = Machine::new("Laptop".into(), &windows, 0);
        let groups: Vec<_> = machine
            .tabs
            .iter()
            .map(|tab| machine.group_of(tab).map(|group| group.name.as_str()))
            .collect();
        assert_eq!(groups, [Some("Work"), Some("Home"), None]);
        assert_eq!(machine.groups.len(), 2);
    }

    #[test]
    fn only_pages_of_the_web_sync() {
        let urls = [
            "",
            "about:settings",
            "file:///secret.txt",
            "http://a.example/",
        ];
        let tabs = urls.iter().map(|url| tab(url, None)).collect();
        let machine = Machine::new("Laptop".into(), &[window("Work", tabs)], 0);
        let synced: Vec<_> = machine.tabs.iter().map(|tab| tab.url.as_str()).collect();
        assert_eq!(synced, ["http://a.example/"]);
    }

    #[test]
    fn a_machine_writes_its_record_when_it_changed_or_is_a_day_old() {
        let mut machines = Machines::new();
        assert_eq!(update(&mut machines, "a", Some(machine(0)), 0).len(), 1);
        let later = DAY - 1;
        assert_eq!(update(&mut machines, "a", Some(machine(later)), later), []);
        assert_eq!(update(&mut machines, "a", None, DAY), []);
        assert_eq!(update(&mut machines, "a", Some(machine(DAY)), DAY).len(), 1);
        let renamed = Machine {
            name: "Desktop".into(),
            ..machine(DAY)
        };
        let changes = update(&mut machines, "a", Some(renamed.clone()), DAY);
        assert_eq!(changes, [("a".to_owned(), Some(renamed))]);
    }

    #[test]
    fn a_machine_that_is_gone_for_long_is_forgotten() {
        let mut machines =
            Machines::from([("this".into(), machine(0)), ("other".into(), machine(0))]);
        assert_eq!(update(&mut machines, "this", None, EXPIRY), []);
        let changes = update(&mut machines, "this", None, EXPIRY + 1);
        assert_eq!(changes, [("other".to_owned(), None)]);
        assert_eq!(machines.into_keys().collect::<Vec<_>>(), ["this"]);
    }
}
