use serde::{Deserialize, de::Error as _};

use crate::bookmarks::BookmarkId;

/// An open about:bookmarks page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookmarksPageId(pub u64);

/// What Ladybird's about:bookmarks page asks the browser for, when the engine can't do it without a window. `None` for a
/// folder is the bookmarks bar.
#[derive(Debug, PartialEq)]
pub enum BookmarksPageMessage {
    NewFolder {
        parent: Option<BookmarkId>,
    },
    ShowMenu {
        /// In CSS pixels of the page.
        position: (i32, i32),
        menu: BookmarksPageMenu,
    },
    /// The HTML file of the bookmarks, which the page made.
    Export(String),
}

#[derive(Debug, PartialEq)]
pub enum BookmarksPageMenu {
    Item(BookmarkId),
    /// The page has these items selected.
    Selection(Vec<BookmarkId>),
    /// The empty space of the folder.
    Folder(Option<BookmarkId>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewFolder {
    target_folder_id: Option<BookmarkId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShowContextMenu {
    client_x: i32,
    client_y: i32,
    #[serde(default)]
    ids: Vec<BookmarkId>,
    id: Option<BookmarkId>,
    target_folder_id: Option<BookmarkId>,
}

impl BookmarksPageMessage {
    pub(in crate::engine) fn parse(name: &str, data: &str) -> Result<Self, serde_json::Error> {
        Ok(match name {
            "newFolder" => {
                let message: NewFolder = serde_json::from_str(data)?;
                Self::NewFolder {
                    parent: message.target_folder_id,
                }
            }
            "showContextMenu" => {
                let message: ShowContextMenu = serde_json::from_str(data)?;
                Self::ShowMenu {
                    position: (message.client_x, message.client_y),
                    menu: match message.id {
                        _ if !message.ids.is_empty() => BookmarksPageMenu::Selection(message.ids),
                        Some(id) => BookmarksPageMenu::Item(id),
                        None => BookmarksPageMenu::Folder(message.target_folder_id),
                    },
                }
            }
            "exportBookmarks" => Self::Export(serde_json::from_str(data)?),
            _ => return Err(serde_json::Error::custom("the message is not known")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_is_for_the_selection_an_item_or_the_folder() {
        let menu = |data: &str| match BookmarksPageMessage::parse("showContextMenu", data) {
            Ok(BookmarksPageMessage::ShowMenu { position, menu }) => {
                assert_eq!(position, (3, 4));
                menu
            }
            message => panic!("{message:?}"),
        };
        assert_eq!(
            menu(r#"{"clientX": 3, "clientY": 4, "ids": ["a", "b"]}"#),
            BookmarksPageMenu::Selection(vec!["a".into(), "b".into()])
        );
        assert_eq!(
            menu(
                r#"{"clientX": 3, "clientY": 4, "id": "c", "targetFolderId": "d", "parentFolderId": "d"}"#
            ),
            BookmarksPageMenu::Item("c".into())
        );
        assert_eq!(
            menu(r#"{"clientX": 3, "clientY": 4, "targetFolderId": null}"#),
            BookmarksPageMenu::Folder(None)
        );
    }

    #[test]
    fn an_unknown_or_malformed_message_is_an_error() {
        assert!(BookmarksPageMessage::parse("other", "{}").is_err());
        assert!(BookmarksPageMessage::parse("newFolder", "null").is_err());
        assert!(BookmarksPageMessage::parse("exportBookmarks", "{}").is_err());
    }
}
