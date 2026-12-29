//! Which side wins when the history changed on this machine and on others: the later of a visit and a removal.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::code::{Keys, random_bytes};

/// All times are in milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisitedPage {
    pub url: String,
    pub title: String,
    pub visited: i64,
}

/// Both ends are included.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimeRange {
    pub since: i64,
    pub until: i64,
}

impl TimeRange {
    fn contains(&self, time: i64) -> bool {
        (self.since..=self.until).contains(&time)
    }
}

/// What a record of the history holds, before its encryption.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum HistoryRecord {
    Page(VisitedPage),
    /// The user removed the page. The record does not name it.
    Removed {
        at: i64,
    },
    /// The user cleared the pages last visited in this time. Each clear has a record of its own.
    Cleared(TimeRange),
}

/// What the engine does to its history. It clears and removes before it adds the visits.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct HistoryChanges {
    pub cleared: Vec<TimeRange>,
    pub removed: Vec<String>,
    pub visited: Vec<VisitedPage>,
}

impl HistoryChanges {
    pub fn is_empty(&self) -> bool {
        self.cleared.is_empty() && self.removed.is_empty() && self.visited.is_empty()
    }
}

/// What the user removed here since the last sync. It names no page, only the IDs of their records.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Removals {
    /// When the user removed each page.
    pages: BTreeMap<String, i64>,
    cleared: Vec<TimeRange>,
    /// The pages that the clears removed.
    cleared_pages: Vec<String>,
}

impl Removals {
    pub fn remove(&mut self, ids: impl IntoIterator<Item = String>, at: i64) {
        self.pages.extend(ids.into_iter().map(|id| (id, at)));
    }

    pub fn clear(&mut self, ids: impl IntoIterator<Item = String>, range: TimeRange) {
        self.cleared.push(range);
        self.cleared_pages.extend(ids);
    }

    /// Forgets the removals that a sync sent. The user can have removed more since it started.
    pub fn forget(&mut self, sent: &Self) {
        self.pages.retain(|id, at| sent.pages.get(id) != Some(at));
        self.cleared
            .drain(..sent.cleared.len().min(self.cleared.len()));
        self.cleared_pages
            .drain(..sent.cleared_pages.len().min(self.cleared_pages.len()));
    }

    pub fn cover(&self, id: &str, visited: i64) -> bool {
        self.pages.get(id).is_some_and(|at| *at >= visited)
            || self.cleared.iter().any(|range| range.contains(visited))
    }
}

pub struct Reconciliation<'a> {
    pub keys: &'a Keys,
    /// The pages visited here since the last sync.
    pub visited: Vec<VisitedPage>,
    pub removals: &'a Removals,
    /// What other machines changed since the last sync, by the ID of the record.
    pub remote: HashMap<String, HistoryRecord>,
    /// All pages of this machine. They are only necessary when `remote` has a removed page.
    pub all_pages: &'a [VisitedPage],
    /// Older visits do not sync, because the server deletes them.
    pub oldest: i64,
    /// This machine did not sync before. What others cleared before it joined is not about its own history.
    pub joins: bool,
}

/// The records to push, `None` for those to delete, and what the engine has to change.
pub type Reconciled = (BTreeMap<String, Option<HistoryRecord>>, HistoryChanges);

impl Reconciliation<'_> {
    pub fn run(self) -> Reconciled {
        let mut push: BTreeMap<String, Option<HistoryRecord>> = self
            .removals
            .cleared_pages
            .iter()
            .map(|id| (id.clone(), None))
            .collect();
        for (id, at) in &self.removals.pages {
            push.insert(id.clone(), Some(HistoryRecord::Removed { at: *at }));
        }
        for page in self.visited {
            // A page that the engine still has was visited after the user removed it.
            if page.visited >= self.oldest {
                push.insert(
                    self.keys.page_id(&page.url),
                    Some(HistoryRecord::Page(page)),
                );
            }
        }

        let mut changes = HistoryChanges::default();
        if !self.joins {
            changes.cleared = self
                .remote
                .values()
                .filter_map(|record| match record {
                    HistoryRecord::Cleared(range) => Some(*range),
                    _ => None,
                })
                .collect();
            push.retain(|_, record| match record {
                Some(HistoryRecord::Page(page)) => !changes
                    .cleared
                    .iter()
                    .any(|range| range.contains(page.visited)),
                _ => true,
            });
        }

        for (id, record) in &self.remote {
            let time = match record {
                HistoryRecord::Page(page) => page.visited,
                HistoryRecord::Removed { at } => *at,
                HistoryRecord::Cleared(_) => continue,
            };
            let is_page = matches!(record, HistoryRecord::Page(_));
            // The user cleared this time here before this machine knew of the visit.
            if is_page
                && self
                    .removals
                    .cleared
                    .iter()
                    .any(|range| range.contains(time))
            {
                push.entry(id.clone()).or_insert(None);
                continue;
            }
            let own_time = match push.get(id) {
                Some(Some(HistoryRecord::Page(page))) => Some(page.visited),
                Some(Some(HistoryRecord::Removed { at })) => Some(*at),
                _ => None,
            };
            if own_time.is_some_and(|own_time| own_time > time || (own_time == time && is_page)) {
                continue;
            }
            push.remove(id);
            if let HistoryRecord::Page(page) = record
                && page.visited >= self.oldest
            {
                changes.visited.push(page.clone());
            }
        }
        for page in self.all_pages {
            if let Some(HistoryRecord::Removed { at }) =
                self.remote.get(&self.keys.page_id(&page.url))
                && *at >= page.visited
            {
                changes.removed.push(page.url.clone());
            }
        }

        for range in &self.removals.cleared {
            let id = random_bytes::<16>()
                .map(|byte| format!("{byte:02x}"))
                .concat();
            push.insert(id, Some(HistoryRecord::Cleared(*range)));
        }
        (push, changes)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::code::SyncCode, *};

    const URL: &str = "https://example.com/";

    fn page(visited: i64) -> VisitedPage {
        VisitedPage {
            url: URL.into(),
            title: "Example".into(),
            visited,
        }
    }

    struct Case {
        visited: Option<i64>,
        removed: Option<i64>,
        cleared: Option<TimeRange>,
        remote: Option<HistoryRecord>,
        has: Option<i64>,
        joins: bool,
    }

    const NOTHING: Case = Case {
        visited: None,
        removed: None,
        cleared: None,
        remote: None,
        has: None,
        joins: false,
    };

    /// Returns the pushed records, with the page's own first, and the changes.
    fn run(case: Case) -> (Vec<Option<HistoryRecord>>, HistoryChanges) {
        let keys = SyncCode::generate("https://sync.example.com".into()).keys();
        let id = keys.page_id(URL);
        let mut removals = Removals::default();
        if let Some(at) = case.removed {
            removals.remove([id.clone()], at);
        }
        if let Some(range) = case.cleared {
            removals.clear([id.clone()], range);
        }
        let remote_id = match case.remote {
            Some(HistoryRecord::Cleared(_)) => "a clear".to_owned(),
            _ => id.clone(),
        };
        let all_pages: Vec<_> = case.has.map(page).into_iter().collect();
        let (mut push, changes) = Reconciliation {
            keys: &keys,
            visited: case.visited.map(page).into_iter().collect(),
            removals: &removals,
            remote: case
                .remote
                .map(|record| (remote_id, record))
                .into_iter()
                .collect(),
            all_pages: &all_pages,
            oldest: 100,
            joins: case.joins,
        }
        .run();
        let own = push.remove(&id);
        (own.into_iter().chain(push.into_values()).collect(), changes)
    }

    fn visits(visited: i64) -> HistoryChanges {
        HistoryChanges {
            visited: vec![page(visited)],
            ..Default::default()
        }
    }

    #[test]
    fn the_later_visit_wins() {
        use HistoryRecord::Page;
        let sync = |visited, remote| {
            run(Case {
                visited,
                remote: Some(Page(page(remote))),
                ..NOTHING
            })
        };
        assert_eq!(sync(None, 200), (vec![], visits(200)));
        assert_eq!(sync(Some(150), 200), (vec![], visits(200)));
        let own = vec![Some(Page(page(250)))];
        assert_eq!(sync(Some(250), 200), (own, HistoryChanges::default()));
    }

    #[test]
    fn a_removal_wins_over_an_earlier_visit_only() {
        use HistoryRecord::{Page, Removed};
        // The user removed the page here.
        let here = |removed, remote| {
            run(Case {
                removed: Some(removed),
                remote: Some(Page(page(remote))),
                ..NOTHING
            })
        };
        assert_eq!(
            here(300, 200),
            (vec![Some(Removed { at: 300 })], HistoryChanges::default())
        );
        assert_eq!(here(300, 400), (vec![], visits(400)));

        // The user removed the page on another machine.
        let there = |visited, removed| {
            run(Case {
                visited: Some(visited),
                has: Some(visited),
                remote: Some(Removed { at: removed }),
                ..NOTHING
            })
        };
        let removes = HistoryChanges {
            removed: vec![URL.into()],
            ..Default::default()
        };
        assert_eq!(there(200, 300), (vec![], removes));
        assert_eq!(
            there(400, 300),
            (vec![Some(Page(page(400)))], HistoryChanges::default())
        );
    }

    #[test]
    fn a_page_visited_again_after_its_removal_is_pushed() {
        let (push, _) = run(Case {
            visited: Some(400),
            removed: Some(300),
            ..NOTHING
        });
        assert_eq!(push, [Some(HistoryRecord::Page(page(400)))]);
    }

    #[test]
    fn a_clear_here_deletes_the_records_and_tells_the_others() {
        let range = TimeRange {
            since: 200,
            until: 300,
        };
        let clear = |remote| {
            run(Case {
                cleared: Some(range),
                remote: Some(HistoryRecord::Page(page(remote))),
                ..NOTHING
            })
        };
        let marker = Some(HistoryRecord::Cleared(range));
        assert_eq!(
            clear(250),
            (vec![None, marker.clone()], HistoryChanges::default())
        );
        assert_eq!(clear(350), (vec![marker], visits(350)));
    }

    #[test]
    fn a_clear_there_reaches_visits_that_were_not_pushed_yet() {
        let range = TimeRange {
            since: 200,
            until: 300,
        };
        let clear = |visited, joins| {
            run(Case {
                visited: Some(visited),
                remote: Some(HistoryRecord::Cleared(range)),
                joins,
                ..NOTHING
            })
        };
        let clears = HistoryChanges {
            cleared: vec![range],
            ..Default::default()
        };
        let own = |visited| vec![Some(HistoryRecord::Page(page(visited)))];
        assert_eq!(clear(250, false), (vec![], clears.clone()));
        assert_eq!(clear(350, false), (own(350), clears));
        assert_eq!(clear(250, true), (own(250), HistoryChanges::default()));
    }

    #[test]
    fn pages_older_than_the_server_keeps_do_not_sync() {
        let old = run(Case {
            visited: Some(50),
            ..NOTHING
        });
        assert_eq!(old, (vec![], HistoryChanges::default()));
        let old = run(Case {
            remote: Some(HistoryRecord::Page(page(50))),
            ..NOTHING
        });
        assert_eq!(old, (vec![], HistoryChanges::default()));
    }

    #[test]
    fn removals_during_a_sync_stay_for_the_next_one() {
        let range = TimeRange { since: 0, until: 9 };
        let mut removals = Removals::default();
        removals.remove(["a".into(), "b".into()], 1);
        removals.clear(["c".into()], range);
        let sent = removals.clone();
        removals.remove(["b".into(), "d".into()], 2);
        removals.clear(["e".into()], range);
        removals.forget(&sent);

        let mut left = Removals::default();
        left.remove(["b".into(), "d".into()], 2);
        left.clear(["e".into()], range);
        assert_eq!(removals, left);
    }
}
