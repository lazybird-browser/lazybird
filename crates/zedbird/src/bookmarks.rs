//! Bookmarks, kept in a file in the profile directory, one per line as the URL, a tab, and the title.

use std::path::PathBuf;

use gpui::SharedString;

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
        // A title can hold no tab or line break, which separate the entries in the file.
        let title: String = title
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.bookmarks.push(Bookmark {
            url: url.to_owned().into(),
            title: title.trim().to_owned().into(),
        });
        self.save();
    }

    pub fn remove(&mut self, url: &str) {
        self.bookmarks.retain(|bookmark| bookmark.url != url);
        self.save();
    }

    fn save(&self) {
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
