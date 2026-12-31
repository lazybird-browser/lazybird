use super::*;
use crate::bookmarks::BookmarkId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionPromptKind {
    Install,
    Permissions,
}

/// All text is plain text.
#[derive(Clone, Debug)]
pub struct ExtensionPrompt {
    pub kind: ExtensionPromptKind,
    pub request: u64,
    pub title: String,
    pub subtitle: Option<String>,
    pub intro: String,
    /// `true` marks a heading. The lines after a heading go under it.
    pub lines: Vec<(bool, String)>,
    pub notice: Option<String>,
    pub accept_label: String,
}

/// An extension can have both buttons, each with a popup and a menu of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionButton {
    Action,
    PageAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtensionClick {
    pub button: ExtensionButton,
    /// A middle click tells the extension even if the button has a popup.
    pub is_middle_click: bool,
    /// The bits of [`crate::page::modifier_bits`].
    pub modifiers: u32,
}

/// The values are for the active tab.
#[derive(Clone, Debug)]
pub struct ExtensionAction {
    pub id: String,
    /// `None` for an extension that has no button, but has items for the Tools menu.
    pub button: Option<ExtensionButton>,
    pub name: String,
    pub title: String,
    pub badge_text: String,
    pub badge_background_color: Option<gpui::Hsla>,
    pub badge_text_color: Option<gpui::Hsla>,
    pub enabled: bool,
    /// The user put the button in the toolbar, not in the menu of the extensions button.
    pub pinned: bool,
    pub has_options_page: bool,
    pub icon: Option<Frame>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionSidebarChoice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionPopupEvent {
    Open,
    Resize,
    Close,
}

/// A menu of the browser that extensions add items to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionMenuOwner {
    Tab,
    /// A toolbar button of the extension with the ID.
    Button(String, ExtensionButton),
    /// The items for the Tools menu of the extension with the ID, which has no button.
    Tools(String),
    Bookmark(BookmarkId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtensionMenuItem {
    pub extension_id: String,
    pub extension_name: String,
    pub id: u64,
    pub parent: Option<u64>,
    pub kind: ExtensionMenuItemKind,
    pub title: String,
    pub enabled: bool,
    pub checked: bool,
    pub icon: Option<Arc<gpui::Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionMenuItemKind {
    Normal,
    Checkbox,
    Radio,
    Separator,
}

/// `width` and `height` are in CSS pixels. Input to the popup's page goes to `popup_tab`.
#[derive(Clone, Debug)]
pub struct ExtensionPopupChange {
    pub event: ExtensionPopupEvent,
    pub popup_tab: TabId,
    pub owner_tab: TabId,
    pub extension_id: String,
    pub width: u32,
    pub height: u32,
}
