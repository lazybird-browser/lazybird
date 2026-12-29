//! A three-way merge of the bookmarks: this machine's, the other machines', and those of the last sync, which both sides
//! started from.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

/// An item as Ladybird's `BookmarkStore` writes it, without its icon and without the time of its last change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncedBookmark {
    pub id: String,
    #[serde(rename = "dateAdded", default)]
    pub date_added: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    Bookmark { url: String },
    Folder { children: Vec<SyncedBookmark> },
}

/// Counts the bookmarks in all folders, without the folders.
pub fn count(items: &[SyncedBookmark]) -> usize {
    items
        .iter()
        .map(|item| match &item.kind {
            Kind::Bookmark { .. } => 1,
            Kind::Folder { children } => count(children),
        })
        .sum()
}

impl SyncedBookmark {
    fn children(&self) -> &[Self] {
        match &self.kind {
            Kind::Folder { children } => children,
            Kind::Bookmark { .. } => &[],
        }
    }

    fn children_mut(&mut self) -> &mut [Self] {
        match &mut self.kind {
            Kind::Folder { children } => children,
            Kind::Bookmark { .. } => &mut [],
        }
    }

    fn url(&self) -> Option<&str> {
        match &self.kind {
            Kind::Bookmark { url } => Some(url),
            Kind::Folder { .. } => None,
        }
    }

    /// Whether the user changed the item itself. Its children are items of their own.
    fn is_same_as(&self, other: &Self) -> bool {
        self.title == other.title && self.url() == other.url()
    }
}

/// `None` is the bookmarks bar.
type Parent<'a> = Option<&'a str>;

#[derive(Default)]
struct Tree<'a> {
    items: HashMap<&'a str, (&'a SyncedBookmark, Parent<'a>)>,
    /// The IDs in each folder.
    order: HashMap<Parent<'a>, Vec<&'a str>>,
    /// Every ID, parents before their children.
    ids: Vec<&'a str>,
}

impl<'a> Tree<'a> {
    fn new(items: &'a [SyncedBookmark]) -> Self {
        let mut tree = Self::default();
        tree.add(items, None);
        tree
    }

    fn add(&mut self, items: &'a [SyncedBookmark], parent: Parent<'a>) {
        for item in items {
            self.items.insert(&item.id, (item, parent));
            self.order.entry(parent).or_default().push(&item.id);
            self.ids.push(&item.id);
            self.add(item.children(), Some(&item.id));
        }
    }

    fn order(&self, parent: Parent<'a>) -> &[&'a str] {
        self.order.get(&parent).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// With no `base`, this machine joins the others. Then the bookmarks of both sides stay.
pub fn merge(
    base: Option<&[SyncedBookmark]>,
    local: &[SyncedBookmark],
    remote: &[SyncedBookmark],
) -> Vec<SyncedBookmark> {
    let mut joined = Vec::new();
    let base = match base {
        Some(base) => base,
        None => {
            joined = local.to_vec();
            take_ids_of_same_items(&mut joined, remote);
            &[]
        }
    };
    let local = if joined.is_empty() { local } else { &joined };
    let (base, local, remote) = (Tree::new(base), Tree::new(local), Tree::new(remote));

    let mut merged: HashMap<&str, (&SyncedBookmark, Parent)> = HashMap::new();
    let mut ids = Vec::new();
    let only_local = local
        .ids
        .iter()
        .filter(|id| !remote.items.contains_key(**id));
    for id in remote.ids.iter().chain(only_local).copied() {
        let (base, local, remote) = (
            base.items.get(id).copied(),
            local.items.get(id).copied(),
            remote.items.get(id).copied(),
        );
        let changed = |(item, parent): (&SyncedBookmark, Parent)| {
            base.is_none_or(|(base, base_parent)| !item.is_same_as(base) || parent != base_parent)
        };
        let item = match (local, remote) {
            (Some(local), Some(remote)) => match base {
                // If both sides changed the item, this machine's change wins, for the item and its folder apart.
                Some(base) => (
                    if local.0.is_same_as(base.0) {
                        remote.0
                    } else {
                        local.0
                    },
                    if local.1 == base.1 { remote.1 } else { local.1 },
                ),
                None => remote,
            },
            // The other side removed it, or never had it. A changed item stays.
            (Some(only), None) | (None, Some(only)) if changed(only) => only,
            _ => continue,
        };
        merged.insert(id, item);
        ids.push(id);
    }

    // The folder of an item can be gone, or two folders can each have moved into the other. Then the item goes to the
    // bookmarks bar.
    for id in &ids {
        let mut seen = HashSet::from([*id]);
        let mut parent = merged[id].1;
        while let Some(folder) = parent {
            let is_folder = merged
                .get(folder)
                .is_some_and(|(item, _)| item.url().is_none());
            if !is_folder || !seen.insert(folder) {
                break;
            }
            parent = merged[folder].1;
        }
        let is_lost = merged[id].1.is_some_and(|folder| {
            merged
                .get(folder)
                .is_none_or(|(item, _)| item.url().is_some())
        });
        let is_in_itself = parent == Some(*id);
        if is_lost || is_in_itself {
            merged.get_mut(id).expect("the item is merged").1 = None;
        }
    }

    let mut members: HashMap<Parent, Vec<&str>> = HashMap::new();
    for id in &ids {
        members.entry(merged[id].1).or_default().push(id);
    }
    build(None, &merged, &members, &base, &local, &remote)
}

fn build<'a>(
    parent: Parent<'a>,
    merged: &HashMap<&'a str, (&'a SyncedBookmark, Parent<'a>)>,
    members: &HashMap<Parent<'a>, Vec<&'a str>>,
    base: &Tree<'a>,
    local: &Tree<'a>,
    remote: &Tree<'a>,
) -> Vec<SyncedBookmark> {
    let members_here = members.get(&parent).map(Vec::as_slice).unwrap_or(&[]);
    // The order of the side that changed it wins, and this machine's when both did.
    let common = |tree: &Tree<'a>, other: &Tree<'a>| -> Vec<&'a str> {
        let others: HashSet<_> = other.order(parent).iter().collect();
        let ids = tree.order(parent).iter();
        ids.filter(|id| others.contains(id)).copied().collect()
    };
    let local_moved = common(local, base) != common(base, local);
    let (first, second) = if local_moved {
        (local, remote)
    } else {
        (remote, local)
    };

    let is_member: HashSet<_> = members_here.iter().copied().collect();
    let mut order: Vec<&str> = Vec::new();
    for tree in [first, second] {
        let mut previous = None;
        for id in tree.order(parent) {
            let Some(id) = is_member.get(id).copied() else {
                continue;
            };
            if !order.contains(&id) {
                let index = previous
                    .and_then(|previous| order.iter().position(|other| *other == previous))
                    .map_or(0, |index| index + 1);
                order.insert(index, id);
            }
            previous = Some(id);
        }
    }
    for id in members_here {
        if !order.contains(id) {
            order.push(id);
        }
    }

    order
        .into_iter()
        .map(|id| {
            let mut item = merged[id].0.clone();
            if let Kind::Folder { children } = &mut item.kind {
                *children = build(Some(id), merged, members, base, local, remote);
            }
            item
        })
        .collect()
}

/// The same bookmarks have other IDs on a machine that did not sync before. So each one takes the ID of the remote
/// bookmark with its URL, and each folder that of the remote folder with its name in the same place.
fn take_ids_of_same_items(local: &mut [SyncedBookmark], remote: &[SyncedBookmark]) {
    fn ids(items: &[SyncedBookmark], ids_of_urls: &mut HashMap<String, VecDeque<String>>) {
        for item in items {
            if let Some(url) = item.url() {
                ids_of_urls
                    .entry(url.to_owned())
                    .or_default()
                    .push_back(item.id.clone());
            }
            ids(item.children(), ids_of_urls);
        }
    }
    fn take(
        local: &mut [SyncedBookmark],
        remote: &[SyncedBookmark],
        ids_of_urls: &mut HashMap<String, VecDeque<String>>,
        used: &mut HashSet<String>,
    ) {
        for item in local {
            let mut same_folder: &[SyncedBookmark] = &[];
            let id = match item.url() {
                Some(url) => ids_of_urls.get_mut(url).and_then(VecDeque::pop_front),
                None => remote
                    .iter()
                    .find(|other| {
                        other.url().is_none()
                            && other.title == item.title
                            && !used.contains(&other.id)
                    })
                    .map(|folder| {
                        same_folder = folder.children();
                        folder.id.clone()
                    }),
            };
            if let Some(id) = id {
                used.insert(id.clone());
                item.id = id;
            }
            take(item.children_mut(), same_folder, ids_of_urls, used);
        }
    }
    let mut ids_of_urls = HashMap::new();
    ids(remote, &mut ids_of_urls);
    take(local, remote, &mut ids_of_urls, &mut HashSet::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bookmark(id: &str) -> SyncedBookmark {
        named(id, id)
    }

    fn named(id: &str, title: &str) -> SyncedBookmark {
        SyncedBookmark {
            id: id.into(),
            date_added: 1,
            title: Some(title.into()),
            kind: Kind::Bookmark {
                url: format!("https://{id}.example/"),
            },
        }
    }

    fn folder(id: &str, children: Vec<SyncedBookmark>) -> SyncedBookmark {
        SyncedBookmark {
            id: id.into(),
            date_added: 1,
            title: Some(id.into()),
            kind: Kind::Folder { children },
        }
    }

    /// `a f(b c)` is a bookmark, and a folder with two more.
    fn tree(text: &str) -> Vec<SyncedBookmark> {
        fn parse(tokens: &mut std::iter::Peekable<std::str::Chars>) -> Vec<SyncedBookmark> {
            let mut items = Vec::new();
            while let Some(token) = tokens.next() {
                match token {
                    ')' => break,
                    ' ' => {}
                    id if tokens.peek() == Some(&'(') => {
                        tokens.next();
                        items.push(folder(&id.to_string(), parse(tokens)));
                    }
                    id => items.push(bookmark(&id.to_string())),
                }
            }
            items
        }
        parse(&mut text.chars().peekable())
    }

    fn text(items: &[SyncedBookmark]) -> String {
        let items: Vec<_> = items
            .iter()
            .map(|item| match &item.kind {
                Kind::Bookmark { .. } => item.id.clone(),
                Kind::Folder { children } => format!("{}({})", item.id, text(children)),
            })
            .collect();
        items.join(" ")
    }

    #[test]
    fn each_side_keeps_the_changes_of_the_other() {
        for (base, local, remote, merged) in [
            // Added on both sides, also in the middle.
            ("a b", "a x b", "a b y", "a x b y"),
            ("", "a", "b", "a b"),
            // Removed on one side.
            ("a b c", "a c", "a b c", "a c"),
            ("a b c", "a b c", "b c", "b c"),
            ("a b c", "b c", "a b", "b"),
            ("a", "", "a", ""),
            // Moved on one side.
            ("a b f()", "a f(b)", "a b f() c", "a f(b) c"),
            ("a b c", "c a b", "a b c d", "c d a b"),
            ("a b c", "a b c x", "c b a", "c x b a"),
            // Moved on both sides: this machine wins.
            ("a f() g()", "f(a) g()", "f() g(a)", "f(a) g()"),
            // A new bookmark in a folder that the other side removed.
            ("f(a)", "f(a x)", "", "x"),
            // Each folder moved into the other.
            ("f() g()", "g(f())", "f(g())", "f(g())"),
        ] {
            let result = merge(Some(&tree(base)), &tree(local), &tree(remote));
            assert_eq!(text(&result), merged, "{base:?}, {local:?}, {remote:?}");
        }
    }

    #[test]
    fn a_change_wins_over_a_removal_and_over_no_change() {
        let base = [bookmark("a")];
        let changed = [named("a", "New name")];
        assert_eq!(merge(Some(&base), &changed, &base), changed);
        assert_eq!(merge(Some(&base), &base, &changed), changed);
        assert_eq!(merge(Some(&base), &changed, &[]), changed);
        assert_eq!(merge(Some(&base), &[], &changed), changed);
        let local = [named("a", "Local name")];
        assert_eq!(merge(Some(&base), &local, &changed), local);
    }

    #[test]
    fn a_merge_of_its_own_result_changes_nothing() {
        let (base, local, remote) = (tree("a b f(c)"), tree("f(c a) x"), tree("b f(c y) z"));
        let merged = merge(Some(&base), &local, &remote);
        assert_eq!(merge(Some(&base), &local, &merged), merged);
        assert_eq!(merge(Some(&base), &merged, &merged), merged);
        assert_eq!(merge(Some(&merged), &merged, &merged), merged);
    }

    #[test]
    fn a_machine_that_joins_adds_only_what_the_others_do_not_have() {
        let with_id = |mut item: SyncedBookmark, id: &str| {
            item.id = id.into();
            item
        };
        let remote = tree("a f(b)");
        let local = [
            with_id(bookmark("b"), "1"),
            with_id(
                folder("f", vec![with_id(bookmark("a"), "2"), bookmark("x")]),
                "3",
            ),
            // The user has this one two times.
            with_id(bookmark("a"), "4"),
        ];
        assert_eq!(text(&merge(None, &local, &remote)), "a f(x b) 4");
        assert_eq!(merge(None, &[], &remote), remote);
        assert_eq!(merge(None, &remote, &[]), remote);
        assert_eq!(merge(None, &remote, &remote), remote);
    }

    #[test]
    fn the_items_of_the_engine_are_read_without_their_icons() {
        let items: Vec<SyncedBookmark> = serde_json::from_str(
            r#"[{"id": "f", "dateAdded": 1, "lastModified": 2, "type": "folder", "title": "f", "children": [
                {"id": "b", "dateAdded": 1, "lastModified": 2, "type": "bookmark", "title": "b", "url": "https://b.example/",
                 "faviconHash": "ff"}
            ]}]"#,
        )
        .unwrap();
        assert_eq!(items, tree("f(b)"));
        let json = serde_json::to_string(&items).unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<SyncedBookmark>>(&json).unwrap(),
            items
        );
    }
}
