//! Bookmarks, kept in a file in the profile directory, one per line as the URL, a tab, and the title.

use std::path::PathBuf;

use gpui::SharedString;

/// A title as the file can hold it: without the tabs and line breaks that separate the entries.
fn clean_title(title: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    title.trim().to_owned()
}

pub struct Bookmark {
    pub url: SharedString,
    pub title: SharedString,
}

pub struct Bookmarks {
    path: Option<PathBuf>,
    bookmarks: Vec<Bookmark>,
}

impl Bookmarks {
    pub fn load(path: Option<PathBuf>) -> Self {
        let bookmarks = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|contents| {
                contents
                    .lines()
                    .filter_map(|line| {
                        let (url, title) = line.split_once('\t').unwrap_or((line, ""));
                        (!url.is_empty()).then(|| Bookmark {
                            url: url.to_owned().into(),
                            title: title.to_owned().into(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { path, bookmarks }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Bookmark> {
        self.bookmarks.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.bookmarks.is_empty()
    }

    pub fn contains(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|bookmark| bookmark.url == url)
    }

    /// Bookmarks the page, or removes its bookmark if it has one.
    pub fn toggle(&mut self, url: &str, title: &str) {
        if url.is_empty() {
            return;
        }
        if self.contains(url) {
            self.remove(url);
            return;
        }
        self.bookmarks.push(Bookmark {
            url: url.to_owned().into(),
            title: clean_title(title).into(),
        });
        self.save();
    }

    pub fn remove(&mut self, url: &str) {
        self.bookmarks.retain(|bookmark| bookmark.url != url);
        self.save();
    }

    /// Changes the bookmark at `index`, unless another bookmark has the new URL already.
    pub fn edit(&mut self, index: usize, url: &str, title: &str) -> Result<(), &'static str> {
        let url = url.trim();
        if url.is_empty() {
            return Err("A bookmark needs a URL.");
        }
        if self
            .bookmarks
            .iter()
            .enumerate()
            .any(|(other, bookmark)| other != index && bookmark.url == url)
        {
            return Err("Another bookmark has this URL.");
        }
        let Some(bookmark) = self.bookmarks.get_mut(index) else {
            return Err("The bookmark is gone.");
        };
        bookmark.url = url.to_owned().into();
        bookmark.title = clean_title(title).into();
        self.save();
        Ok(())
    }

    pub fn get(&self, index: usize) -> Option<&Bookmark> {
        self.bookmarks.get(index)
    }

    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let contents: String = self
            .bookmarks
            .iter()
            .map(|bookmark| format!("{}\t{}\n", bookmark.url, bookmark.title))
            .collect();
        if let Err(error) = std::fs::write(path, contents) {
            log::error!(
                "Unable to save the bookmarks to {}: {error}",
                path.display()
            );
        }
    }
}
