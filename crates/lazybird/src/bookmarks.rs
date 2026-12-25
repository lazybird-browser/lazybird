//! The items at the top level are the items of the bookmarks bar.
//!
//! Older versions kept one bookmark on each line of a file: the URL, a tab, and the title. When the JSON file does not
//! exist, the browser moves those bookmarks into it.

use std::path::{Path, PathBuf};

use gpui::SharedString;
use serde::{Deserialize, Serialize};

use crate::profile::{load_json, save_json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BookmarkId(pub u64);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum BookmarkNode {
    Bookmark {
        id: BookmarkId,
        url: SharedString,
        title: SharedString,
    },
    Folder {
        id: BookmarkId,
        title: SharedString,
        children: Vec<BookmarkNode>,
    },
}

impl BookmarkNode {
    pub fn id(&self) -> BookmarkId {
        match self {
            Self::Bookmark { id, .. } | Self::Folder { id, .. } => *id,
        }
    }

    pub fn title(&self) -> &SharedString {
        match self {
            Self::Bookmark { title, .. } | Self::Folder { title, .. } => title,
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
    pub title: SharedString,
    pub depth: usize,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    next_id: u64,
    items: Vec<BookmarkNode>,
}

pub struct Bookmarks {
    path: Option<PathBuf>,
    items: Vec<BookmarkNode>,
    next_id: u64,
}

/// A page title can contain control characters. The bar shows each title on one line, so this replaces them with
/// spaces.
fn clean_title(title: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    title.trim().to_owned()
}

impl Bookmarks {
    /// Without a directory, [`Bookmarks::save`] writes nothing.
    pub fn load(directory: Option<&Path>) -> Self {
        let path = directory.map(|directory| directory.join("lazybird-bookmarks.json"));
        let file = path.as_deref().and_then(load_json::<File>);
        let mut bookmarks = Self {
            path,
            items: Vec::new(),
            next_id: 1,
        };
        match file {
            Some(file) => {
                bookmarks.items = file.items;
                bookmarks.next_id = file.next_id.max(1);
            }
            None => {
                if let Some(directory) = directory {
                    bookmarks.migrate_lines(&directory.join("lazybird-bookmarks.tsv"));
                }
            }
        }
        bookmarks
    }

    fn migrate_lines(&mut self, path: &Path) {
        let Ok(contents) = std::fs::read_to_string(path) else {
            return;
        };
        for line in contents.lines() {
            let (url, title) = line.split_once('\t').unwrap_or((line, ""));
            if !url.is_empty() {
                self.add_bookmark(None, url, title);
            }
        }
        log::info!("Moved the bookmarks of {} into JSON", path.display());
    }

    fn allocate_id(&mut self) -> BookmarkId {
        let id = BookmarkId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn items(&self) -> &[BookmarkNode] {
        &self.items
    }

    pub fn contains(&self, url: &str) -> bool {
        fn contains(items: &[BookmarkNode], url: &str) -> bool {
            items.iter().any(|item| match item {
                BookmarkNode::Bookmark { url: other, .. } => other == url,
                BookmarkNode::Folder { children, .. } => contains(children, url),
            })
        }
        contains(&self.items, url)
    }

    pub fn get(&self, id: BookmarkId) -> Option<&BookmarkNode> {
        fn find(items: &[BookmarkNode], id: BookmarkId) -> Option<&BookmarkNode> {
            items.iter().find_map(|item| {
                if item.id() == id {
                    return Some(item);
                }
                match item {
                    BookmarkNode::Folder { children, .. } => find(children, id),
                    BookmarkNode::Bookmark { .. } => None,
                }
            })
        }
        find(&self.items, id)
    }

    fn get_mut(&mut self, id: BookmarkId) -> Option<&mut BookmarkNode> {
        fn find(items: &mut [BookmarkNode], id: BookmarkId) -> Option<&mut BookmarkNode> {
            for item in items {
                if item.id() == id {
                    return Some(item);
                }
                if let BookmarkNode::Folder { children, .. } = item
                    && let Some(found) = find(children, id)
                {
                    return Some(found);
                }
            }
            None
        }
        find(&mut self.items, id)
    }

    /// `None` is the bar. Returns `None` when `folder` is not a folder.
    fn children_mut(&mut self, folder: Option<BookmarkId>) -> Option<&mut Vec<BookmarkNode>> {
        match folder {
            None => Some(&mut self.items),
            Some(folder) => match self.get_mut(folder)? {
                BookmarkNode::Folder { children, .. } => Some(children),
                BookmarkNode::Bookmark { .. } => None,
            },
        }
    }

    /// If the URL has bookmarks, this removes all of them, also the bookmarks in folders. If not, it adds a bookmark to
    /// the bar.
    pub fn toggle(&mut self, url: &str, title: &str) {
        if url.is_empty() {
            return;
        }
        if self.contains(url) {
            self.remove_url(url);
        } else {
            self.add_bookmark(None, url, title);
        }
    }

    pub fn add_bookmark(
        &mut self,
        folder: Option<BookmarkId>,
        url: &str,
        title: &str,
    ) -> BookmarkId {
        let id = self.allocate_id();
        let node = BookmarkNode::Bookmark {
            id,
            url: url.trim().to_owned().into(),
            title: clean_title(title).into(),
        };
        match self.children_mut(folder) {
            Some(children) => children.push(node),
            None => self.items.push(node),
        }
        self.save();
        id
    }

    pub fn add_folder(&mut self, parent: Option<BookmarkId>, title: &str) -> BookmarkId {
        let id = self.allocate_id();
        let node = BookmarkNode::Folder {
            id,
            title: clean_title(title).into(),
            children: Vec::new(),
        };
        match self.children_mut(parent) {
            Some(children) => children.push(node),
            None => self.items.push(node),
        }
        self.save();
        id
    }

    fn take(&mut self, id: BookmarkId) -> Option<BookmarkNode> {
        fn take(items: &mut Vec<BookmarkNode>, id: BookmarkId) -> Option<BookmarkNode> {
            if let Some(index) = items.iter().position(|item| item.id() == id) {
                return Some(items.remove(index));
            }
            items.iter_mut().find_map(|item| match item {
                BookmarkNode::Folder { children, .. } => take(children, id),
                BookmarkNode::Bookmark { .. } => None,
            })
        }
        take(&mut self.items, id)
    }

    /// Removing a folder also removes all the items in it.
    pub fn remove(&mut self, id: BookmarkId) {
        if self.take(id).is_some() {
            self.save();
        }
    }

    fn remove_url(&mut self, url: &str) {
        fn remove(items: &mut Vec<BookmarkNode>, url: &str) {
            items.retain(
                |item| !matches!(item, BookmarkNode::Bookmark { url: other, .. } if other == url),
            );
            for item in items {
                if let BookmarkNode::Folder { children, .. } = item {
                    remove(children, url);
                }
            }
        }
        remove(&mut self.items, url);
        self.save();
    }

    /// `None` for `url` keeps the URL of the bookmark. A folder ignores `url`.
    pub fn edit(
        &mut self,
        id: BookmarkId,
        url: Option<&str>,
        title: &str,
    ) -> Result<(), &'static str> {
        let url = url.map(str::trim);
        if url.is_some_and(str::is_empty) {
            return Err("A bookmark needs a URL.");
        }
        match self.get_mut(id) {
            Some(BookmarkNode::Bookmark {
                url: old_url,
                title: old_title,
                ..
            }) => {
                if let Some(url) = url {
                    *old_url = url.to_owned().into();
                }
                *old_title = clean_title(title).into();
            }
            Some(BookmarkNode::Folder {
                title: old_title, ..
            }) => {
                if title.trim().is_empty() {
                    return Err("A folder needs a name.");
                }
                *old_title = clean_title(title).into();
            }
            None => return Err("The bookmark is gone."),
        }
        self.save();
        Ok(())
    }

    /// True when `id` is `ancestor` or is inside it. A folder cannot move into itself or into a folder inside it.
    fn is_within(&self, id: BookmarkId, ancestor: BookmarkId) -> bool {
        self.get(ancestor).is_some_and(|ancestor| {
            fn has(node: &BookmarkNode, id: BookmarkId) -> bool {
                node.id() == id
                    || matches!(node, BookmarkNode::Folder { children, .. } if children.iter().any(|child| has(child, id)))
            }
            has(ancestor, id)
        })
    }

    /// `None` is the bar. The item goes to the end.
    pub fn move_into(&mut self, id: BookmarkId, folder: Option<BookmarkId>) {
        if folder.is_some_and(|folder| self.is_within(folder, id)) {
            return;
        }
        let Some(node) = self.take(id) else {
            return;
        };
        match self.children_mut(folder) {
            Some(children) => children.push(node),
            None => self.items.push(node),
        }
        self.save();
    }

    /// The item also moves into the folder of `target`.
    pub fn move_before(&mut self, id: BookmarkId, target: BookmarkId) {
        if id == target || self.is_within(target, id) {
            return;
        }
        let Some(node) = self.take(id) else {
            return;
        };
        fn insert(
            items: &mut Vec<BookmarkNode>,
            target: BookmarkId,
            node: BookmarkNode,
        ) -> Result<(), BookmarkNode> {
            if let Some(index) = items.iter().position(|item| item.id() == target) {
                items.insert(index, node);
                return Ok(());
            }
            let mut node = node;
            for item in items.iter_mut() {
                if let BookmarkNode::Folder { children, .. } = item {
                    match insert(children, target, node) {
                        Ok(()) => return Ok(()),
                        Err(returned) => node = returned,
                    }
                }
            }
            Err(node)
        }
        if let Err(node) = insert(&mut self.items, target, node) {
            self.items.push(node);
        }
        self.save();
    }

    /// Depth first, in the order that a menu shows them.
    pub fn folders(&self) -> Vec<FolderEntry> {
        fn walk(items: &[BookmarkNode], depth: usize, folders: &mut Vec<FolderEntry>) {
            for item in items {
                if let BookmarkNode::Folder {
                    id,
                    title,
                    children,
                } = item
                {
                    folders.push(FolderEntry {
                        id: *id,
                        title: title.clone(),
                        depth,
                    });
                    walk(children, depth + 1, folders);
                }
            }
        }
        let mut folders = Vec::new();
        walk(&self.items, 0, &mut folders);
        folders
    }

    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let file = File {
            next_id: self.next_id,
            items: self.items.clone(),
        };
        if let Err(error) = save_json(path, &file) {
            log::error!(
                "Unable to save the bookmarks to {}: {error}",
                path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_is_kept_when_new_bookmarks_are_saved() {
        let profile = tempfile::tempdir().unwrap();
        let mut bookmarks = Bookmarks::load(Some(profile.path()));
        bookmarks.add_bookmark(None, "https://old.example", "Old");
        bookmarks.save();
        let path = profile.path().join("lazybird-bookmarks.json");
        let saved = std::fs::read_to_string(&path).unwrap();
        let damaged = &saved[..saved.len() / 2];
        std::fs::write(&path, damaged).unwrap();

        let mut bookmarks = Bookmarks::load(Some(profile.path()));
        assert!(bookmarks.items().is_empty());
        bookmarks.add_bookmark(None, "https://new.example", "New");
        bookmarks.save();
        let kept = profile.path().join("lazybird-bookmarks.json.damaged");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), damaged);
        assert!(Bookmarks::load(Some(profile.path())).contains("https://new.example"));
    }

    #[test]
    fn folders_hold_bookmarks_and_cannot_hold_themselves() {
        let mut bookmarks = Bookmarks::load(None);
        let folder = bookmarks.add_folder(None, "News");
        let inner = bookmarks.add_folder(Some(folder), "Daily");
        let page = bookmarks.add_bookmark(None, "https://example.com", "Example");
        bookmarks.move_into(page, Some(inner));
        assert!(bookmarks.contains("https://example.com"));
        assert_eq!(bookmarks.items().len(), 1);
        assert_eq!(
            bookmarks.get(folder).map(BookmarkNode::urls),
            Some(vec!["https://example.com".into()])
        );

        bookmarks.move_into(folder, Some(inner));
        assert_eq!(bookmarks.items().len(), 1);
        assert_eq!(bookmarks.folders().len(), 2);

        bookmarks.toggle("https://example.com", "");
        assert!(!bookmarks.contains("https://example.com"));
    }

    #[test]
    fn moving_before_an_item_puts_it_in_that_item_s_folder() {
        let mut bookmarks = Bookmarks::load(None);
        let a = bookmarks.add_bookmark(None, "https://a.example", "A");
        let folder = bookmarks.add_folder(None, "Folder");
        let b = bookmarks.add_bookmark(Some(folder), "https://b.example", "B");
        bookmarks.move_before(a, b);
        assert_eq!(bookmarks.items().len(), 1);
        assert_eq!(
            bookmarks.get(folder).map(BookmarkNode::urls),
            Some(vec!["https://a.example".into(), "https://b.example".into()])
        );
    }
}
