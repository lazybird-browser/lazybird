use gpui::{Hsla, WindowAppearance, rgb};

/// The colors of the browser's chrome, which follow the system's appearance.
#[derive(Clone, Copy)]
pub struct Theme {
    pub chrome: Hsla,
    pub sidebar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted_text: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub field: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    pub status: Hsla,
    pub warning: Hsla,
}

impl Default for Theme {
    fn default() -> Self {
        Self::for_appearance(WindowAppearance::Light)
    }
}

impl Theme {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self {
                chrome: rgb(0xeceef1).into(),
                sidebar: rgb(0xe4e7eb).into(),
                border: rgb(0xd0d4da).into(),
                text: rgb(0x1f2328).into(),
                muted_text: rgb(0x6e7781).into(),
                hover: rgb(0xd8dce2).into(),
                selected: rgb(0xffffff).into(),
                field: rgb(0xffffff).into(),
                accent: rgb(0x2f6feb).into(),
                selection: rgb(0xb6d1ff).into(),
                status: rgb(0xf6f8fa).into(),
                warning: rgb(0xb35900).into(),
            },
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self {
                chrome: rgb(0x23262b).into(),
                sidebar: rgb(0x1c1f23).into(),
                border: rgb(0x383d45).into(),
                text: rgb(0xe6e8eb).into(),
                muted_text: rgb(0x8b929b).into(),
                hover: rgb(0x2e3238).into(),
                selected: rgb(0x353a42).into(),
                field: rgb(0x16181b).into(),
                accent: rgb(0x4c8dff).into(),
                selection: rgb(0x264f8f).into(),
                status: rgb(0x2b2f35).into(),
                warning: rgb(0xf0a04b).into(),
            },
        }
    }
}
