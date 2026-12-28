//! about:bookmarks is Ladybird's page. The bridge answers its messages, except for those that need a window.

use std::path::PathBuf;

use gpui::{Context, Pixels, Point, Window};

use super::{
    Browser, ShowBookmarks, bookmarks_bar::EditorKind, page_popups::Entry, tabs::on_browser,
};
use crate::{
    bookmarks::{BookmarkId, BookmarkNode},
    engine::{
        BookmarksPageId, BookmarksPageMenu, BookmarksPageMessage, Engine, ExtensionMenuOwner,
    },
    profile::replace_file,
};

const URL: &str = "about:bookmarks";

impl Browser {
    pub(super) fn show_bookmarks(
        &mut self,
        _: &ShowBookmarks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_browser_page(URL, window, cx);
    }

    pub(super) fn bookmarks_page_message(
        &mut self,
        page: BookmarksPageId,
        message: BookmarksPageMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match message {
            BookmarksPageMessage::NewFolder { parent } => {
                self.open_bookmark_editor(EditorKind::NewFolder { parent }, window, cx)
            }
            BookmarksPageMessage::ShowMenu { position, menu } => {
                let position = self.position_in_bookmarks_page(position, window);
                let owner = match &menu {
                    BookmarksPageMenu::Item(id) => Some(ExtensionMenuOwner::Bookmark(id.clone())),
                    BookmarksPageMenu::Selection(_) | BookmarksPageMenu::Folder(_) => None,
                };
                let entries = match menu {
                    BookmarksPageMenu::Item(id) => self.bookmark_entries(&id, cx),
                    BookmarksPageMenu::Selection(ids) => {
                        Some(self.selected_bookmarks_entries(page, &ids, cx))
                    }
                    BookmarksPageMenu::Folder(parent) => {
                        Some(self.bookmarks_page_folder_entries(parent, cx))
                    }
                };
                if let (Some(position), Some(entries)) = (position, entries) {
                    let contents = match owner {
                        Some(owner) => self.with_extension_items(entries, self.active_tab, owner),
                        None => entries.into(),
                    };
                    self.show_chrome_menu_at_pointer(contents, position, window, cx);
                }
            }
            BookmarksPageMessage::Export(html) => self.save_exported_bookmarks(html, window, cx),
        }
    }

    fn save_exported_bookmarks(
        &mut self,
        html: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let directory = std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Downloads"))
            .unwrap_or_else(|| PathBuf::from("/"));
        let chosen = cx.prompt_for_new_path(&directory, Some("bookmarks.html"));
        cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(path))) => path,
                Ok(Err(error)) => {
                    log::error!("Unable to ask where to save the bookmarks: {error:#}");
                    return;
                }
                Ok(Ok(None)) | Err(_) => return,
            };
            let saved = cx
                .background_executor()
                .spawn(async move { replace_file(&path, html.as_bytes()).map(|()| path) })
                .await;
            this.update_in(cx, |this, window, cx| match saved {
                Ok(path) => this.show_notice("Exported the bookmarks", Some(path), window, cx),
                Err(error) => {
                    log::error!("Unable to export the bookmarks: {error}");
                    this.show_notice("Unable to export the bookmarks", None, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn position_in_bookmarks_page(
        &self,
        (x, y): (i32, i32),
        window: &Window,
    ) -> Option<Point<Pixels>> {
        // Either pane of a split view can show the page.
        let tab = [
            self.active_tab,
            self.split.as_ref().map(|split| split.right),
        ]
        .into_iter()
        .flatten()
        .filter_map(|id| self.tabs.iter().find(|tab| tab.id == id))
        .find(|tab| tab.url.starts_with(URL))?;
        let scale = tab.zoom as f32 * window.scale_factor();
        self.page_to_window(tab.id, x as f32 * scale, y as f32 * scale)
    }

    /// The page moves and deletes its selection itself, as it asks the user first.
    fn selected_bookmarks_entries(
        &self,
        page: BookmarksPageId,
        ids: &[BookmarkId],
        cx: &mut Context<Self>,
    ) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let urls: Vec<_> = {
            let bookmarks = self.bookmarks.borrow();
            ids.iter()
                .filter_map(|id| bookmarks.get(id))
                .flat_map(BookmarkNode::urls)
                .collect()
        };
        let tell_page = |tell: fn(&Engine, BookmarksPageId)| {
            on_browser(&browser, move |this, _, _| {
                if let Some(engine) = &this.engine {
                    tell(engine, page);
                }
            })
        };
        vec![
            Entry::item(
                format!("Open All in Tabs ({})", urls.len()),
                on_browser(&browser, {
                    let urls = urls.clone();
                    move |this, window, cx| {
                        for url in &urls {
                            this.open_tab(url, window, cx);
                        }
                    }
                }),
            )
            .enabled(!urls.is_empty()),
            Entry::Separator,
            Entry::item(
                "Move\u{2026}",
                tell_page(Engine::move_selection_of_bookmarks_page),
            ),
            Entry::item(
                "Delete",
                tell_page(Engine::delete_selection_of_bookmarks_page),
            ),
        ]
    }

    fn bookmarks_page_folder_entries(
        &self,
        parent: Option<BookmarkId>,
        cx: &mut Context<Self>,
    ) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        vec![Entry::item(
            "New Folder\u{2026}",
            on_browser(&browser, move |this, window, cx| {
                let parent = parent.clone();
                this.open_bookmark_editor(EditorKind::NewFolder { parent }, window, cx)
            }),
        )]
    }
}
