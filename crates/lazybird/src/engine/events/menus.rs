use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextMenuKind {
    #[default]
    Page,
    Link,
    Image,
    Media,
}

#[derive(Clone, Debug, Default)]
pub struct ContextMenu {
    pub kind: ContextMenuKind,
    /// In device pixels of the page.
    pub position: (f32, f32),
    pub is_editable: bool,
    /// The selected text can be only white space. Then there is nothing to search for.
    pub has_selection: bool,
    /// The selected text as a URL. `None` when the text is not a URL.
    pub selected_url: Option<String>,
    /// The label of a search for the selected text. `None` when there is no search engine.
    pub search_label: Option<String>,
    pub misspelled_word: Option<String>,
    pub spelling_guesses: Vec<String>,
    pub link: Option<Link>,
    /// The URL of the image or the media.
    pub source_url: Option<String>,
    pub image_can_be_copied: bool,
    pub media: Option<MediaState>,
    /// The developer tools can show the element only while a client is connected to them.
    pub can_inspect_element: bool,
    /// The menu can copy a link that scrolls to the selected text and highlights it.
    pub makes_link_to_highlight: bool,
    /// The text that [`ContextMenuAction::LookUp`] shows the definition of. Always `None` outside macOS.
    pub look_up_text: Option<String>,
    /// Names the menu in [`EngineEvent::ExtensionMenuChanged`] and to [`Engine::hide_extension_menu`].
    pub extension_menu: u64,
    /// The items of each extension follow each other, and each item follows its parent.
    pub extension_items: Vec<ExtensionMenuItem>,
    /// The extension whose page the menu is for made the menu its own. Its items come first, without a submenu of its
    /// name.
    pub overriding_extension: Option<String>,
    /// The extension wants none of the browser's items.
    pub hides_browser_items: bool,
}

#[derive(Clone, Debug)]
pub struct Link {
    /// "Link", "Email Address" or "Phone Number".
    pub noun: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MediaState {
    pub is_video: bool,
    pub is_playing: bool,
    pub is_muted: bool,
    pub has_controls: bool,
    pub is_looping: bool,
    pub is_fullscreen: bool,
    pub can_enter_picture_in_picture: bool,
    pub is_picture_in_picture: bool,
    /// 1 is the normal speed. `None` when the element ignores changes to its speed.
    pub playback_rate: Option<f64>,
}

/// The action applies to the element that the menu opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuAction {
    OpenLinkInNewTab,
    OpenLinkInNewWindow,
    OpenLinkInPrivateWindow,
    CopyLink,
    DownloadLink,
    SaveLinkAs,
    /// The source is the image or the media.
    OpenSourceInNewTab,
    OpenSource,
    CopySourceUrl,
    SaveSourceAs,
    CopyImage,
    OpenSelectedUrlInNewTab,
    SearchSelection,
    /// The index of the guess in [`ContextMenu::spelling_guesses`].
    ReplaceMisspelling(u32),
    IgnoreSpelling,
    LearnSpelling,
    Media(MediaToggle),
    /// The speed of the media in hundredths of its normal speed.
    SetPlaybackRate(u32),
    InspectElement,
    CopyLinkToHighlight,
    /// Shows the definition of [`ContextMenu::look_up_text`].
    LookUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaToggle {
    Play,
    Mute,
    Controls,
    Loop,
    PictureInPicture,
    Fullscreen,
}

#[derive(Clone, Debug)]
pub struct SelectDropdown {
    pub request: u64,
    /// The rectangle of the element, in device pixels of the page: x, y, width and height.
    pub rect: (f32, f32, f32, f32),
    pub items: Vec<SelectItem>,
}

impl SelectDropdown {
    /// Suggestions belong to a text field. The user continues to type in the field while they show.
    pub fn is_suggestions(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, SelectItem::Suggestion { .. }))
    }
}

#[derive(Clone, Debug)]
pub enum SelectItem {
    Option {
        id: u32,
        label: String,
        selected: bool,
        disabled: bool,
        in_group: bool,
    },
    /// The options of the group follow it.
    Group(String),
    Separator,
    Suggestion {
        id: u32,
        label: String,
        value: String,
    },
}
