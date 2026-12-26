use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    Url,
    /// A page of the browser itself, such as `about:settings`.
    BrowserPage,
    History,
    Bookmark,
    Search,
    /// No search engine is set. So the suggestion offers to choose one.
    ChooseSearchEngine,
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
    pub favicon: Option<Arc<gpui::Image>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocationBarDestination {
    Url,
    Search,
    /// The text as the user typed it. The engine decides whether it is a URL or a search.
    #[default]
    TypedText,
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
