//! The engine keeps the bookmarks, in Ladybird's `BookmarkStore`. This is the browser's copy of them, to show. The
//! engine sends them again after each change. The items at the top level are the items of the bookmarks bar.

use std::{collections::HashMap, path::Path, sync::Arc};

use gpui::{Image, SharedString};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::profile::{create_profile_directory, load_json, save_json};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct BookmarkId(pub SharedString);

#[cfg(test)]
impl From<&'static str> for BookmarkId {
    fn from(id: &'static str) -> Self {
        Self(id.into())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum BookmarkNode {
    Bookmark {
        id: BookmarkId,
        url: SharedString,
        #[serde(default, deserialize_with = "one_line")]
        title: SharedString,
        /// Names the icon for [`Bookmarks::icon`].
        #[serde(rename = "faviconHash")]
        icon_hash: Option<SharedString>,
    },
    Folder {
        id: BookmarkId,
        #[serde(default, deserialize_with = "one_line")]
        title: SharedString,
        children: Vec<BookmarkNode>,
    },
}

/// The title of a page can contain control characters, but the bar and the menus show it on one line.
fn one_line<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SharedString, D::Error> {
    let title = String::deserialize(deserializer)?.replace(char::is_control, " ");
    Ok(title.trim().to_owned().into())
}

impl BookmarkNode {
    pub fn id(&self) -> &BookmarkId {
        match self {
            Self::Bookmark { id, .. } | Self::Folder { id, .. } => id,
        }
    }

    /// What to show for the item. An item can have no title.
    pub fn label(&self) -> SharedString {
        match self {
            Self::Bookmark { url, title, .. } if title.is_empty() => url.clone(),
            Self::Folder { title, .. } if title.is_empty() => "Untitled Folder".into(),
            Self::Bookmark { title, .. } | Self::Folder { title, .. } => title.clone(),
        }
    }

    pub fn is_folder(&self) -> bool {
        matches!(self, Self::Folder { .. })
    }

    pub fn urls(&self) -> Vec<SharedString> {
        match self {
            Self::Bookmark { url, .. } => vec![url.clone()],
            Self::Folder { children, .. } => children.iter().flat_map(Self::urls).collect(),
        }
    }
}

pub struct FolderEntry {
    pub id: BookmarkId,
    pub label: SharedString,
    pub depth: usize,
}

#[derive(Default)]
pub struct Bookmarks {
    /// `None` until the engine sends them.
    items: Option<Vec<BookmarkNode>>,
    icons: HashMap<SharedString, Arc<Image>>,
}

/// Call this before the engine starts, as it reads the file then. Ladybird fills a missing file with links to its own
/// website, and writes over a damaged one.
pub fn prepare_file(profile: &Path) {
    let path = profile.join("config/Bookmarks.json");
    if load_json::<Value>(&path).is_some() {
        return;
    }
    let saved = create_profile_directory(&profile.join("config"))
        .and_then(|()| save_json(&path, &json!({ "version": 2, "items": [] })));
    if let Err(error) = saved {
        log::error!("Unable to write {}: {error}", path.display());
    }
}

impl Bookmarks {
    pub fn set_items(&mut self, items: Vec<BookmarkNode>) {
        self.items = Some(items);
    }

    pub fn add_icon(&mut self, hash: SharedString, icon: Arc<Image>) {
        self.icons.insert(hash, icon);
    }

    pub fn icon(&self, hash: &SharedString) -> Option<Arc<Image>> {
        self.icons.get(hash).cloned()
    }

    pub fn items(&self) -> &[BookmarkNode] {
        self.items.as_deref().unwrap_or_default()
    }

    /// False until the browser knows whether there are bookmarks.
    pub fn are_known_to_be_empty(&self) -> bool {
        self.items.as_ref().is_some_and(Vec::is_empty)
    }

    pub fn contains(&self, url: &str) -> bool {
        !self.ids_for_url(url).is_empty()
    }

    /// The bookmarks of the URL, also those in folders.
    pub fn ids_for_url(&self, url: &str) -> Vec<BookmarkId> {
        fn find(items: &[BookmarkNode], url: &str, ids: &mut Vec<BookmarkId>) {
            for item in items {
                match item {
                    BookmarkNode::Bookmark { id, url: other, .. } if other == url => {
                        ids.push(id.clone())
                    }
                    BookmarkNode::Bookmark { .. } => {}
                    BookmarkNode::Folder { children, .. } => find(children, url, ids),
                }
            }
        }
        let mut ids = Vec::new();
        find(self.items(), url, &mut ids);
        ids
    }

    pub fn get(&self, id: &BookmarkId) -> Option<&BookmarkNode> {
        fn find<'a>(items: &'a [BookmarkNode], id: &BookmarkId) -> Option<&'a BookmarkNode> {
            items.iter().find_map(|item| match item {
                item if item.id() == id => Some(item),
                BookmarkNode::Folder { children, .. } => find(children, id),
                BookmarkNode::Bookmark { .. } => None,
            })
        }
        find(self.items(), id)
    }

    /// The items of the folder, or of the bar for `None`. `None` when the folder is gone.
    pub fn children(&self, folder: Option<&BookmarkId>) -> Option<&[BookmarkNode]> {
        let Some(folder) = folder else {
            return Some(self.items());
        };
        match self.get(folder)? {
            BookmarkNode::Folder { children, .. } => Some(children),
            BookmarkNode::Bookmark { .. } => None,
        }
    }

    /// Whether `folder` is `item` or is somewhere inside it.
    pub fn is_within(&self, folder: &BookmarkId, item: &BookmarkId) -> bool {
        fn contains(node: &BookmarkNode, id: &BookmarkId) -> bool {
            node.id() == id
                || matches!(node, BookmarkNode::Folder { children, .. }
                    if children.iter().any(|child| contains(child, id)))
        }
        self.get(item).is_some_and(|item| contains(item, folder))
    }

    /// The folder where the menu of the item adds new items: a folder itself, or the folder that has the bookmark. `None`
    /// is the bar.
    pub fn folder_for_new_items(&self, id: &BookmarkId) -> Option<BookmarkId> {
        if self.get(id)?.is_folder() {
            return Some(id.clone());
        }
        self.folders()
            .into_iter()
            .map(|folder| folder.id)
            .find(|folder| {
                matches!(self.get(folder), Some(BookmarkNode::Folder { children, .. })
                if children.iter().any(|child| child.id() == id))
            })
    }

    /// Depth first, in the order that a menu shows them.
    pub fn folders(&self) -> Vec<FolderEntry> {
        fn walk(items: &[BookmarkNode], depth: usize, folders: &mut Vec<FolderEntry>) {
            for item in items {
                if let BookmarkNode::Folder { id, children, .. } = item {
                    folders.push(FolderEntry {
                        id: id.clone(),
                        label: item.label(),
                        depth,
                    });
                    walk(children, depth + 1, folders);
                }
            }
        }
        let mut folders = Vec::new();
        walk(self.items(), 0, &mut folders);
        folders
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_items_of_the_engine_are_read() {
        let items: Vec<BookmarkNode> = serde_json::from_str(
            r#"[
                {"id": "a", "dateAdded": 1, "lastModified": 2, "type": "bookmark", "url": "https://a.example/",
                 "title": " A\npage ", "faviconHash": "ff", "faviconIsSiteFallback": true},
                {"id": "f", "dateAdded": 1, "lastModified": 2, "type": "folder", "children": [
                    {"id": "b", "dateAdded": 1, "lastModified": 2, "type": "bookmark", "url": "https://b.example/"}
                ]}
            ]"#,
        )
        .unwrap();
        let labels: Vec<_> = items.iter().map(BookmarkNode::label).collect();
        assert_eq!(labels, ["A page", "Untitled Folder"]);
        assert!(
            matches!(&items[0], BookmarkNode::Bookmark { icon_hash: Some(hash), .. } if hash == "ff")
        );

        let mut bookmarks = Bookmarks::default();
        assert!(!bookmarks.are_known_to_be_empty());
        bookmarks.set_items(items);
        let inner = bookmarks.get(&"b".into()).unwrap();
        assert_eq!(inner.label(), "https://b.example/");
        assert_eq!(
            bookmarks.ids_for_url("https://b.example/"),
            [BookmarkId::from("b")]
        );
    }

    #[test]
    fn a_new_or_damaged_file_starts_empty_and_a_good_one_stays() {
        let profile = tempfile::tempdir().unwrap();
        let config = profile.path().join("config");
        let path = config.join("Bookmarks.json");
        let read = || std::fs::read_to_string(&path).unwrap();

        prepare_file(profile.path());
        let empty = read();
        assert_eq!(
            serde_json::from_str::<Value>(&empty).unwrap()["items"],
            json!([])
        );

        let good = r#"{"version":2,"items":[{"id":"a"}]}"#;
        std::fs::write(&path, good).unwrap();
        prepare_file(profile.path());
        assert_eq!(read(), good);

        std::fs::write(&path, &good[..20]).unwrap();
        prepare_file(profile.path());
        assert_eq!(read(), empty);
        let kept = std::fs::read_to_string(config.join("Bookmarks.json.damaged")).unwrap();
        assert_eq!(kept, good[..20]);
    }
}
