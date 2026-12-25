use super::*;

/// A picture-in-picture window, which floats above the other windows and shows the video of `owner_tab`'s page. Input to
/// the window's page goes to `tab`, as for a tab, and so does the window's size.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureInPictureChange {
    pub tab: TabId,
    pub owner_tab: TabId,
    pub event: PictureInPictureEvent,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PictureInPictureEvent {
    /// `layer` is the CoreAnimation context that shows the window's page. `None` when its frames come through
    /// [`EngineEvent::FrameReady`].
    Open {
        size: PictureInPictureSize,
        layer: Option<NonZeroU32>,
    },
    /// The video changed its shape. The window takes the new size.
    Resize(PictureInPictureSize),
    LayerChanged(Option<NonZeroU32>),
    /// The user asked to watch the video in its tab again. The window closes with [`PictureInPictureEvent::Close`].
    BackToTab,
    /// The page handled the press of the primary button. A drag of a press that the page did not claim moves the window.
    PressHandled {
        page_claimed_press: bool,
    },
    Close,
}

/// In CSS pixels. The window keeps the aspect ratio of `size`, between `minimum` and `maximum`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureInPictureSize {
    pub size: gpui::Size<f32>,
    pub minimum: gpui::Size<f32>,
    pub maximum: gpui::Size<f32>,
}
