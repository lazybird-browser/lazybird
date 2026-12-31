use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    /// The address that the user typed.
    Url,
    /// A page of the browser itself, such as `about:settings`.
    BrowserPage,
    History,
    Bookmark,
    Search,
    /// No search engine is set. So the suggestion offers to choose one.
    ChooseSearchEngine,
    /// An address that the search engine suggests.
    RemoteUrl,
    /// Text for an extension, after its keyword.
    Extension,
}

impl SuggestionKind {
    pub(in crate::engine) fn from_code(code: u32) -> Self {
        match code {
            sys::LB_SUGGESTION_BROWSER_PAGE => Self::BrowserPage,
            sys::LB_SUGGESTION_HISTORY => Self::History,
            sys::LB_SUGGESTION_BOOKMARK => Self::Bookmark,
            sys::LB_SUGGESTION_SEARCH => Self::Search,
            sys::LB_SUGGESTION_CHOOSE_SEARCH_ENGINE => Self::ChooseSearchEngine,
            sys::LB_SUGGESTION_REMOTE_URL => Self::RemoteUrl,
            sys::LB_SUGGESTION_EXTENSION => Self::Extension,
            _ => Self::Url,
        }
    }

    pub(in crate::engine) fn code(self) -> u32 {
        match self {
            Self::Url => sys::LB_SUGGESTION_URL,
            Self::BrowserPage => sys::LB_SUGGESTION_BROWSER_PAGE,
            Self::History => sys::LB_SUGGESTION_HISTORY,
            Self::Bookmark => sys::LB_SUGGESTION_BOOKMARK,
            Self::Search => sys::LB_SUGGESTION_SEARCH,
            Self::ChooseSearchEngine => sys::LB_SUGGESTION_CHOOSE_SEARCH_ENGINE,
            Self::RemoteUrl => sys::LB_SUGGESTION_REMOTE_URL,
            Self::Extension => sys::LB_SUGGESTION_EXTENSION,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    /// The shell loads this text when the user picks the suggestion.
    pub text: String,
    /// The location bar shows this text.
    pub display_text: String,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    /// Ladybird lets the location bar complete the typed text to this suggestion, as to a site the user visits often.
    pub can_be_inline_completed: bool,
    /// Ladybird lets Enter go to this suggestion without the user choosing it.
    pub can_be_automatically_selected: bool,
    /// The suggestion is for the text as typed.
    pub is_verbatim: bool,
    pub is_visited_host: bool,
    pub relevance: i32,
    pub favicon: Option<Arc<gpui::Image>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocationBarDestination {
    /// The engine reads the text as an address if it can, and searches for it otherwise.
    #[default]
    Url,
    Search,
}

/// The user typed `input` in the location bar and went to `destination`. The engine learns from this what to complete
/// that input to next time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocationBarUse {
    pub input: String,
    pub destination: String,
    pub destination_kind: LocationBarDestination,
    /// The user chose the suggestion themselves, not by taking the completion or the first suggestion.
    pub was_explicit: bool,
}

/// The user types the keyword and a space in the location bar to give text to the extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionKeyword {
    /// Names the extension until it reloads.
    pub extension_load: u64,
    pub keyword: String,
    /// What the extension does with the text.
    pub description: String,
    pub runs_in_private_windows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionSuggestion {
    pub id: u64,
    /// The text after the keyword.
    pub content: String,
    pub description: String,
    pub is_deletable: bool,
}
