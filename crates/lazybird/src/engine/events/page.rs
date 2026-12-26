use super::*;

/// Each indicator stays on for a few seconds after the page stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabIndicators {
    pub playing_audio: bool,
    pub using_location: bool,
    pub using_microphone: bool,
    pub using_camera: bool,
    /// The page captures a screen or a window. [`EngineEvent::DisplaySharing`] says which, before this is set.
    pub sharing_display: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedDisplayKind {
    Screen,
    Window,
}

/// A screen or a window that the page of a tab captures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedDisplay {
    pub kind: SharedDisplayKind,
    /// The name of the screen or the title of the window, which can be empty.
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputMethodState {
    /// The focused field accepts text.
    pub enabled: bool,
    pub sensitive: bool,
    /// In device pixels of the page: x, y, width and height.
    pub caret: Option<[i32; 4]>,
}

/// What Ladybird tells about the URL of a page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageAddress {
    /// The URL as a person reads it: the domain in Unicode, unless it could pass for another, and percent-encoded text
    /// decoded.
    pub address_text: String,
    /// `address_text` shortened, for example without the scheme.
    pub display_text: String,
    /// With the port, if the URL has one. Empty for a page that has no host.
    pub host: String,
    /// The page came over plain HTTP from another machine.
    pub is_insecure: bool,
}

#[derive(Clone)]
pub struct HistoryPage {
    pub url: String,
    /// The host without `www.`, with the port if the URL has one.
    pub site_key: String,
    pub title: String,
    pub favicon_png: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionHistoryEntry {
    /// What [`Engine::go_to_history_step`] takes.
    pub step: i32,
    pub url: String,
    /// `None` when the history has no title for the page, as in private windows.
    pub title: Option<String>,
}

impl std::fmt::Debug for HistoryPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HistoryPage({}, {:?})", self.url, self.title)
    }
}

/// Text of the page to show the definition of, drawn over the text as the page draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct DictionaryLookup {
    pub text: String,
    /// `None` draws the text in the system's font.
    pub font: Option<LookUpFont>,
    /// The start of the text's baseline, in device pixels of the page.
    pub position: (f32, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LookUpFont {
    pub family: String,
    /// A CSS font weight.
    pub weight: u16,
    pub italic: bool,
    /// In points of the screen, with the zoom of the page.
    pub point_size: f32,
    /// `None` for the font's own optical size at `point_size`.
    pub optical_size: Option<f32>,
}

/// Tightly packed BGRA pixels with straight alpha. GPUI paints this format.
#[derive(Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub device_pixel_ratio: f32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Frame({}x{} at {}x)",
            self.width, self.height, self.device_pixel_ratio
        )
    }
}

/// The cursor that a page shows over itself.
#[derive(Clone, Debug, PartialEq)]
pub enum PageCursor {
    Standard(CursorStyle),
    /// CSS `cursor: none`.
    Hidden,
    Image(Arc<CursorImage>),
}

impl Default for PageCursor {
    fn default() -> Self {
        Self::Standard(CursorStyle::Arrow)
    }
}

impl PageCursor {
    /// GPUI has no hidden cursor and no cursor images. So where GPUI sets the cursor, those show the arrow.
    pub fn style(&self) -> CursorStyle {
        match self {
            Self::Standard(style) => *style,
            Self::Hidden | Self::Image(_) => CursorStyle::Arrow,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageCrash {
    Crashed,
    /// The engine stopped the page for its memory use.
    OutOfMemory,
}

/// An image that a page shows as its cursor, one pixel to a point.
#[derive(Debug, PartialEq)]
pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    /// Not premultiplied.
    pub bgra: Vec<u8>,
    pub hotspot_x: i32,
    pub hotspot_y: i32,
}
