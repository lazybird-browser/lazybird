use std::{cell::RefCell, ptr::NonNull};

use super::{callbacks::suggestions_from_bridge, *};

/// What the omnibox tells the location bar to do.
#[derive(Debug)]
pub enum OmniboxEvent {
    /// Answer with [`Omnibox::suggestions_arrived`]. A new query replaces the last one.
    Query {
        id: u64,
        text: String,
    },
    CancelQuery,
    /// The field shows `text`, selected from `selection_start` to its end.
    Display {
        text: String,
        selection_start: usize,
    },
    /// The rows under the field, or none.
    Popup {
        suggestions: Vec<Suggestion>,
        selected: Option<usize>,
    },
    Commit {
        text: String,
        destination_kind: LocationBarDestination,
        /// `None` when there is nothing to learn, as when the user goes to choose a search engine.
        used: Option<LocationBarUse>,
    },
    /// For [`Engine::change_extension_input`].
    ExtensionInputChanged {
        extension_load: u64,
        query: u64,
        text: String,
    },
    /// For [`Engine::enter_extension_input`].
    ExtensionInputEntered {
        extension_load: u64,
        suggestion: u64,
        text: String,
    },
    /// For [`Engine::delete_extension_suggestion`].
    DeleteExtensionSuggestion {
        extension_load: u64,
        suggestion: u64,
    },
    /// The user pressed Enter on text for an extension, which can be gone. The editing ends.
    ExtensionInputAccepted,
}

/// The state of a location bar that the user edits, which is Ladybird's. It needs no engine, and each call answers at
/// once: [`Omnibox::take_events`] then returns what to do.
pub struct Omnibox {
    handle: NonNull<sys::LbOmnibox>,
    /// The bridge holds a pointer to this, so it stays in its box.
    outbox: Box<RefCell<Outbox>>,
}

#[derive(Default)]
struct Outbox {
    events: Vec<OmniboxEvent>,
    used: Option<LocationBarUse>,
}

impl Omnibox {
    pub fn new() -> Self {
        let outbox = Box::<RefCell<Outbox>>::default();
        let callbacks = sys::LbOmniboxCallbacks {
            context: (&raw const *outbox).cast_mut().cast(),
            query: on_query,
            cancel_query: on_cancel_query,
            display_changed: on_display_changed,
            popup_changed: on_popup_changed,
            used: on_used,
            committed: on_committed,
            extension_input_changed: on_extension_input_changed,
            extension_input_entered: on_extension_input_entered,
            delete_extension_suggestion: on_delete_extension_suggestion,
            extension_input_accepted: on_extension_input_accepted,
        };
        // SAFETY: The bridge copies the callbacks. Their context lives until the omnibox is destroyed.
        let handle = unsafe { sys::lb_omnibox_create(&callbacks) };
        Self {
            handle: NonNull::new(handle).expect("the bridge makes an omnibox"),
            outbox,
        }
    }

    pub fn take_events(&self) -> Vec<OmniboxEvent> {
        std::mem::take(&mut self.outbox.borrow_mut().events)
    }

    pub fn begin_editing(&self, text: &str) {
        // SAFETY: The omnibox lives. It copies the text.
        unsafe {
            sys::lb_omnibox_begin_editing(self.handle.as_ptr(), text.as_ptr().cast(), text.len())
        };
    }

    pub fn end_editing(&self) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_end_editing(self.handle.as_ptr()) };
    }

    /// A suspended omnibox changes nothing until it resumes.
    pub fn set_suspended(&self, suspended: bool) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_set_suspended(self.handle.as_ptr(), suspended) };
    }

    pub fn text_edited(&self, text: &str, deleted: bool, caret_at_end: bool) {
        // SAFETY: The omnibox lives. It copies the text.
        unsafe {
            sys::lb_omnibox_text_edited(
                self.handle.as_ptr(),
                text.as_ptr().cast(),
                text.len(),
                deleted,
                caret_at_end,
            )
        };
    }

    /// A selection that reaches the end of the text counts as at the end.
    pub fn caret_moved(&self, at_end: bool) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_caret_moved(self.handle.as_ptr(), at_end) };
    }

    /// Does nothing without a completion.
    pub fn accept_completion(&self) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_accept_completion(self.handle.as_ptr()) };
    }

    pub fn return_pressed(&self) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_return_pressed(self.handle.as_ptr()) };
    }

    /// Returns whether Escape closed the suggestions. Otherwise the user stops editing.
    pub fn escape_pressed(&self) -> bool {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_escape_pressed(self.handle.as_ptr()) }
    }

    pub fn select_next(&self) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_select_next(self.handle.as_ptr()) };
    }

    pub fn select_previous(&self) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_select_previous(self.handle.as_ptr()) };
    }

    /// `index` is that of a row of the last [`OmniboxEvent::Popup`].
    pub fn suggestion_clicked(&self, index: usize) {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_suggestion_clicked(self.handle.as_ptr(), index) };
    }

    /// Leave out the keywords of extensions that do not run in this window.
    pub fn set_extension_keywords<'a>(&self, keywords: impl Iterator<Item = &'a ExtensionKeyword>) {
        let keywords: Vec<_> = keywords
            .map(|keyword| sys::LbExtensionKeyword {
                extension_load: keyword.extension_load,
                keyword: bridge_string(&keyword.keyword),
                description: bridge_string(&keyword.description),
                runs_in_private_windows: keyword.runs_in_private_windows,
            })
            .collect();
        // SAFETY: The omnibox lives. It copies the keywords, whose strings outlive the call.
        unsafe {
            sys::lb_omnibox_set_extension_keywords(
                self.handle.as_ptr(),
                keywords.as_ptr(),
                keywords.len(),
            )
        };
    }

    pub fn extension_suggestions_arrived(
        &self,
        extension_load: u64,
        query: u64,
        suggestions: &[ExtensionSuggestion],
    ) {
        let suggestions: Vec<_> = suggestions
            .iter()
            .map(|suggestion| sys::LbExtensionSuggestion {
                id: suggestion.id,
                content: bridge_string(&suggestion.content),
                description: bridge_string(&suggestion.description),
                is_deletable: suggestion.is_deletable,
            })
            .collect();
        // SAFETY: The omnibox lives. It copies the suggestions, whose strings outlive the call.
        unsafe {
            sys::lb_omnibox_extension_suggestions_arrived(
                self.handle.as_ptr(),
                extension_load,
                query,
                suggestions.as_ptr(),
                suggestions.len(),
            )
        };
    }

    /// Returns whether the highlighted row is a suggestion of an extension. Otherwise the key deletes text.
    pub fn delete_selected_suggestion(&self) -> bool {
        // SAFETY: The omnibox lives.
        unsafe { sys::lb_omnibox_delete_selected_suggestion(self.handle.as_ptr()) }
    }

    pub fn suggestions_arrived(&self, query: u64, suggestions: &[Suggestion], is_final: bool) {
        let rows: Vec<_> = suggestions
            .iter()
            .map(|suggestion| {
                let favicon = suggestion
                    .favicon
                    .as_ref()
                    .map_or(&[][..], |favicon| &favicon.bytes);
                sys::LbSuggestion {
                    kind: suggestion.kind.code(),
                    text: bridge_string(&suggestion.text),
                    display_text: bridge_string(&suggestion.display_text),
                    title: bridge_string(suggestion.title.as_deref().unwrap_or_default()),
                    subtitle: bridge_string(suggestion.subtitle.as_deref().unwrap_or_default()),
                    relevance: suggestion.relevance,
                    can_be_inline_completed: suggestion.can_be_inline_completed,
                    can_be_automatically_selected: suggestion.can_be_automatically_selected,
                    is_verbatim: suggestion.is_verbatim,
                    is_visited_host: suggestion.is_visited_host,
                    favicon_png: favicon.as_ptr(),
                    favicon_png_length: favicon.len(),
                }
            })
            .collect();
        // SAFETY: The omnibox lives. It copies the rows, whose strings outlive the call.
        unsafe {
            sys::lb_omnibox_suggestions_arrived(
                self.handle.as_ptr(),
                query,
                rows.as_ptr(),
                rows.len(),
                is_final,
            )
        };
    }
}

impl Drop for Omnibox {
    fn drop(&mut self) {
        // SAFETY: The omnibox lives, and nothing uses it after this.
        unsafe { sys::lb_omnibox_destroy(self.handle.as_ptr()) };
    }
}

fn bridge_string(text: &str) -> sys::LbString {
    sys::LbString {
        characters: text.as_ptr().cast(),
        length: text.len(),
    }
}

/// # Safety
///
/// The context is that of an [`Omnibox`] that lives.
unsafe fn outbox<'a>(context: *mut c_void) -> std::cell::RefMut<'a, Outbox> {
    // SAFETY: The caller passes the outbox of an omnibox.
    unsafe { &*context.cast::<RefCell<Outbox>>() }.borrow_mut()
}

/// # Safety
///
/// The string is valid for the call.
unsafe fn text(string: sys::LbString) -> String {
    // SAFETY: The caller passes a valid string.
    unsafe { callbacks::lb_string(string) }.unwrap_or_default()
}

fn destination_kind(code: u32) -> LocationBarDestination {
    match code {
        sys::LB_LOCATION_BAR_DESTINATION_SEARCH => LocationBarDestination::Search,
        _ => LocationBarDestination::Url,
    }
}

unsafe extern "C" fn on_query(context: *mut c_void, id: u64, query: sys::LbString) {
    // SAFETY: The omnibox calls back with its context and a valid string.
    let (mut outbox, text) = unsafe { (outbox(context), text(query)) };
    outbox.events.push(OmniboxEvent::Query { id, text });
}

unsafe extern "C" fn on_cancel_query(context: *mut c_void) {
    // SAFETY: The omnibox calls back with its context.
    unsafe { outbox(context) }
        .events
        .push(OmniboxEvent::CancelQuery);
}

unsafe extern "C" fn on_display_changed(
    context: *mut c_void,
    display: sys::LbString,
    selection_start: usize,
) {
    // SAFETY: The omnibox calls back with its context and a valid string.
    let (mut outbox, text) = unsafe { (outbox(context), text(display)) };
    outbox.events.push(OmniboxEvent::Display {
        text,
        selection_start,
    });
}

unsafe extern "C" fn on_popup_changed(
    context: *mut c_void,
    suggestions: *const sys::LbSuggestion,
    suggestion_count: usize,
    selected: i64,
) {
    // SAFETY: The omnibox calls back with its context and `suggestion_count` rows that are valid for the call.
    let (mut outbox, suggestions) = unsafe {
        (
            outbox(context),
            suggestions_from_bridge(suggestions, suggestion_count, <[u8]>::to_vec),
        )
    };
    outbox.events.push(OmniboxEvent::Popup {
        suggestions,
        selected: usize::try_from(selected).ok(),
    });
}

unsafe extern "C" fn on_used(
    context: *mut c_void,
    input: sys::LbString,
    destination: sys::LbString,
    kind: u32,
    was_explicit: bool,
) {
    // SAFETY: The omnibox calls back with its context and valid strings.
    let (mut outbox, input, destination) =
        unsafe { (outbox(context), text(input), text(destination)) };
    outbox.used = Some(LocationBarUse {
        input,
        destination,
        destination_kind: destination_kind(kind),
        was_explicit,
    });
}

unsafe extern "C" fn on_committed(context: *mut c_void, committed: sys::LbString, kind: u32) {
    // SAFETY: The omnibox calls back with its context and a valid string.
    let (mut outbox, text) = unsafe { (outbox(context), text(committed)) };
    let used = outbox.used.take();
    outbox.events.push(OmniboxEvent::Commit {
        text,
        destination_kind: destination_kind(kind),
        used,
    });
}

unsafe extern "C" fn on_extension_input_changed(
    context: *mut c_void,
    extension_load: u64,
    query: u64,
    input: sys::LbString,
) {
    // SAFETY: The omnibox calls back with its context and a valid string.
    let (mut outbox, text) = unsafe { (outbox(context), text(input)) };
    outbox.events.push(OmniboxEvent::ExtensionInputChanged {
        extension_load,
        query,
        text,
    });
}

unsafe extern "C" fn on_extension_input_entered(
    context: *mut c_void,
    extension_load: u64,
    suggestion: u64,
    input: sys::LbString,
) {
    // SAFETY: The omnibox calls back with its context and a valid string.
    let (mut outbox, text) = unsafe { (outbox(context), text(input)) };
    outbox.events.push(OmniboxEvent::ExtensionInputEntered {
        extension_load,
        suggestion,
        text,
    });
}

unsafe extern "C" fn on_delete_extension_suggestion(
    context: *mut c_void,
    extension_load: u64,
    suggestion: u64,
) {
    // SAFETY: The omnibox calls back with its context.
    let mut outbox = unsafe { outbox(context) };
    outbox.events.push(OmniboxEvent::DeleteExtensionSuggestion {
        extension_load,
        suggestion,
    });
}

unsafe extern "C" fn on_extension_input_accepted(context: *mut c_void) {
    // SAFETY: The omnibox calls back with its context.
    let mut outbox = unsafe { outbox(context) };
    outbox.events.push(OmniboxEvent::ExtensionInputAccepted);
}
