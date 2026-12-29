#[derive(Clone, Debug)]
pub struct ExternalUrlRequest {
    pub request: u64,
    pub url: String,
    /// The origin of the page that asks. `None` when the origin is opaque.
    pub initiator: Option<String>,
    /// `None` when the application that opens the link is not known.
    pub application: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AuthenticationRequest {
    pub request: u64,
    /// The origin of the server that asks.
    pub origin: String,
    /// The server is of another site than the page of the tab.
    pub other_site: bool,
    /// The connection to the server is not secure.
    pub not_private: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Geolocation,
    Microphone,
    Notifications,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionOutcome {
    /// Allowed while the user visits the site. For notifications, allowed permanently.
    AllowAlways,
    AllowOnce,
    Block,
    /// The user closed the prompt without an answer. So the permission stays undecided.
    Dismissed,
}

#[derive(Clone, Debug)]
pub struct PermissionDevice {
    pub id: String,
    pub label: String,
    pub is_default: bool,
}

#[derive(Clone, Debug)]
pub struct PermissionPrompt {
    pub request: u64,
    pub permission: Permission,
    /// The host of the site, or "This page", or "This file".
    pub requester: String,
    /// The system denies the feature to the browser. The prompt only tells the user.
    pub system_denied_notice: bool,
    /// After the user allows the permission, the system also asks the user.
    pub show_os_hint: bool,
    pub devices: Vec<PermissionDevice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    /// Asks whether to leave a page that has data the user can lose.
    BeforeUnload,
}

/// Who asks with a dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogSpeaker {
    /// The page of the tab.
    Page,
    /// A frame of another origin than the page's, with that origin.
    Frame(String),
    /// A document without an origin to name, such as a sandboxed frame.
    OpaqueOrigin,
}

#[derive(Clone, Debug)]
pub struct Dialog {
    pub kind: DialogKind,
    pub speaker: DialogSpeaker,
    pub message: String,
    /// The initial text in the field of a prompt.
    pub default_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageQuestion {
    Dialog,
    DatePicker,
    FilePicker,
    ColorPicker,
}

/// `input_type` is `date`, `time`, `datetime-local`, `month` or `week`. The values have the format that the `<input>`
/// uses.
#[derive(Clone, Debug)]
pub struct DatePickerRequest {
    pub input_type: String,
    pub value: String,
    pub minimum: String,
    pub maximum: String,
}
