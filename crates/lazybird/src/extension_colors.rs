//! The colors that an extension gives a window with `theme.update()`. They color the bars around the page. The menus,
//! panels and dialogs keep the user's theme, as an extension names no text color for most of them.

use std::collections::HashMap;

use gpui::{Hsla, Rgba, hsla, rgba};
use serde::Deserialize;

use crate::theme::Theme;

/// The contrast that WCAG asks of text.
const MIN_TEXT_CONTRAST: f32 = 4.5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtensionColors {
    is_dark: Option<bool>,
    /// By their names in the manifest key `theme`.
    colors: HashMap<String, Hsla>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Property {
    Color([u8; 4]),
    Name(String),
}

/// The themes of the bars. Without colors of an extension, all are the window's theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarThemes {
    /// The toolbar and the bookmarks bar.
    pub toolbar: Theme,
    /// The tab strip and the sidebar.
    pub tabs: Theme,
    /// The address field. `None` when the field looks as other fields do.
    pub address_field: Option<Theme>,
}

impl From<Theme> for BarThemes {
    fn from(theme: Theme) -> Self {
        Self {
            toolbar: theme,
            tabs: theme,
            address_field: None,
        }
    }
}

impl ExtensionColors {
    /// Ladybird gives each color as `[red, green, blue, alpha]`, and leaves out the ones that it doesn't know.
    pub fn parse(json: &str) -> serde_json::Result<Self> {
        let properties: HashMap<String, Property> = serde_json::from_str(json)?;
        let mut parsed = Self::default();
        for (name, property) in properties {
            match property {
                Property::Color(channels) => {
                    let color = rgba(u32::from_be_bytes(channels)).into();
                    parsed.colors.insert(name, color);
                }
                Property::Name(scheme) if name == "color_scheme" => {
                    parsed.is_dark = Some(scheme == "dark");
                }
                Property::Name(_) => {}
            }
        }
        Ok(parsed)
    }

    pub fn is_empty(&self) -> bool {
        self.is_dark.is_none() && self.colors.is_empty()
    }

    /// Whether the extension asks for a light or a dark window.
    pub fn is_dark(&self) -> Option<bool> {
        self.is_dark
    }

    fn first(&self, names: &[&str]) -> Option<Hsla> {
        names
            .iter()
            .find_map(|name| self.colors.get(*name))
            .copied()
    }

    /// `theme` gives the colors that the extension leaves out.
    pub fn bar_themes(&self, theme: Theme) -> BarThemes {
        let over = |names: &[&str], under: Hsla| match self.first(names) {
            Some(color) => under.blend(color),
            None => under,
        };
        let chrome = over(&["toolbar"], theme.chrome);
        let sidebar = over(&["frame", "sidebar"], theme.sidebar);
        let toolbar_text = self.first(&["toolbar_text", "bookmark_text"]);
        let text = toolbar_text.unwrap_or(theme.text);

        let toolbar = Theme {
            border: self
                .first(&["toolbar_bottom_separator"])
                .unwrap_or_else(|| border_on(chrome, &theme, theme.chrome)),
            hover: self
                .first(&["button_background_hover"])
                .unwrap_or_else(|| hover_on(chrome, &theme, theme.chrome)),
            ..on_background(theme, chrome, text)
        };

        let has_tab_color = self.first(&["tab_selected", "toolbar"]).is_some();
        let selected_in_sidebar = if has_tab_color {
            over(&["tab_selected"], chrome)
        } else {
            theme.selected
        };
        let selected_in_strip = over(&["tab_selected"], chrome);
        let tab_text = self.first(&["tab_text"]).unwrap_or(text);
        let background_tab_text = self.first(&["tab_background_text"]).unwrap_or(text);
        let tabs = Theme {
            sidebar,
            chrome: selected_in_strip,
            selected: selected_in_sidebar,
            // A strip shows the active tab in the color of the toolbar, and a sidebar in its own.
            selected_text: readable(tab_text, &[selected_in_strip, selected_in_sidebar]),
            border: self
                .first(&["tab_background_separator"])
                .unwrap_or_else(|| border_on(sidebar, &theme, theme.sidebar)),
            hover: hover_on(sidebar, &theme, theme.sidebar),
            ..on_background(theme, sidebar, background_tab_text)
        };

        let address_field = self
            .first(&["toolbar_field", "toolbar_field_text"])
            .is_some()
            .then(|| {
                let field = over(&["toolbar_field"], chrome);
                let text = self.first(&["toolbar_field_text"]).unwrap_or(theme.text);
                Theme {
                    field,
                    border: self
                        .first(&["toolbar_field_border"])
                        .unwrap_or_else(|| border_on(field, &theme, theme.field)),
                    hover: hover_on(field, &theme, theme.field),
                    ..on_background(theme, field, text)
                }
            });
        BarThemes {
            toolbar,
            tabs,
            address_field,
        }
    }
}

/// `theme` for text on `background`, which becomes the color of everything that the text can be on.
fn on_background(theme: Theme, background: Hsla, text: Hsla) -> Theme {
    let text = readable(text, &[background]);
    Theme {
        is_dark: is_dark(background),
        chrome: background,
        selected: background,
        text,
        selected_text: text,
        muted_text: readable(background.blend(text.opacity(0.7)), &[background]),
        ..theme
    }
}

fn hover_on(background: Hsla, theme: &Theme, usual_background: Hsla) -> Hsla {
    if background == usual_background {
        theme.hover
    } else if is_dark(background) {
        gpui::white().opacity(0.12)
    } else {
        gpui::black().opacity(0.08)
    }
}

fn border_on(background: Hsla, theme: &Theme, usual_background: Hsla) -> Hsla {
    if background == usual_background {
        theme.border
    } else if is_dark(background) {
        background.blend(gpui::white().opacity(0.18))
    } else {
        background.blend(gpui::black().opacity(0.15))
    }
}

/// `text`, or black or white when `text` is hard to read on one of the backgrounds.
fn readable(text: Hsla, backgrounds: &[Hsla]) -> Hsla {
    let worst_contrast = |text: Hsla| {
        backgrounds
            .iter()
            .map(|background| contrast(background.blend(text), *background))
            .fold(f32::INFINITY, f32::min)
    };
    if worst_contrast(text) >= MIN_TEXT_CONTRAST {
        return text;
    }
    let (black, white) = (hsla(0., 0., 0., 1.), hsla(0., 0., 1., 1.));
    if worst_contrast(white) > worst_contrast(black) {
        white
    } else {
        black
    }
}

/// The background and the text color of an extension's badge. The background is opaque, as the icon is under it.
pub fn badge_colors(
    background: Option<Hsla>,
    text: Option<Hsla>,
    default_background: Hsla,
) -> (Hsla, Hsla) {
    let background = background
        .filter(|color| color.a > 0.)
        .unwrap_or(default_background)
        .alpha(1.);
    let text = text.unwrap_or_else(|| {
        if is_dark(background) {
            gpui::white()
        } else {
            gpui::black()
        }
    });
    (background, text)
}

fn is_dark(background: Hsla) -> bool {
    contrast(gpui::white(), background) > contrast(gpui::black(), background)
}

/// The contrast ratio of WCAG, from 1 to 21.
fn contrast(one: Hsla, other: Hsla) -> f32 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn luminance(color: Hsla) -> f32 {
    let color = Rgba::from(color);
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light_theme() -> Theme {
        Theme::ladybird(false, None, gpui::blue())
    }

    #[test]
    fn a_badge_without_a_text_color_gets_the_one_that_contrasts_most() {
        let color = |rgba: u32| Some(Hsla::from(gpui::rgba(rgba)));
        let yellow = Hsla::from(gpui::rgba(0xffff00ff));
        let (black, white) = (gpui::black(), gpui::white());
        for (background, shown, text) in [
            (color(0x294e5fff), color(0x294e5fff), white),
            (color(0xf0f000ff), color(0xf0f000ff), black),
            (color(0xffffff40), color(0xffffffff), black),
            (color(0x294e5f80), color(0x294e5fff), white),
            (color(0x00000000), Some(yellow), black),
            (None, Some(yellow), black),
        ] {
            assert_eq!(
                badge_colors(background, None, yellow),
                (shown.unwrap(), text)
            );
        }
        let green = gpui::green();
        assert_eq!(badge_colors(None, Some(green), yellow).1, green);
    }

    #[test]
    fn colors_that_are_left_out_stay_those_of_the_theme() {
        let theme = light_theme();
        let bars = ExtensionColors::parse(r#"{"frame":[0,0,128,255]}"#)
            .unwrap()
            .bar_themes(theme);
        assert_eq!(bars.tabs.sidebar, gpui::rgb(0x000080).into());
        assert_eq!(bars.toolbar.chrome, theme.chrome);
        assert_eq!(bars.toolbar.text, theme.text);
        assert_eq!(bars.toolbar.hover, theme.hover);
        assert_eq!(bars.address_field, None);
        assert!(bars.tabs.is_dark && !bars.toolbar.is_dark);
    }

    #[test]
    fn text_stays_readable_on_every_color() {
        for color in ["0,0,0", "255,255,255", "128,128,128", "255,0,0", "20,20,90"] {
            let colors = ExtensionColors::parse(&format!(
                r#"{{"frame":[{color},255],"toolbar":[{color},255],"toolbar_field":[{color},255],
                    "toolbar_text":[{color},255],"tab_background_text":[{color},255],"tab_text":[{color},0],
                    "toolbar_field_text":[{color},255]}}"#
            ))
            .unwrap();
            let bars = colors.bar_themes(light_theme());
            let field = bars.address_field.unwrap();
            for (text, background) in [
                (bars.toolbar.text, bars.toolbar.chrome),
                (bars.toolbar.muted_text, bars.toolbar.chrome),
                (bars.tabs.text, bars.tabs.sidebar),
                (bars.tabs.muted_text, bars.tabs.sidebar),
                (bars.tabs.selected_text, bars.tabs.chrome),
                (bars.tabs.selected_text, bars.tabs.selected),
                (field.text, field.field),
            ] {
                let contrast = contrast(background.blend(text), background);
                assert!(contrast >= MIN_TEXT_CONTRAST, "{color}: {contrast}");
            }
        }
    }

    #[test]
    fn reads_the_color_scheme() {
        let colors = ExtensionColors::parse(r#"{"color_scheme":"dark"}"#).unwrap();
        assert_eq!(colors.is_dark(), Some(true));
        assert!(!colors.is_empty());
        assert!(ExtensionColors::parse("{}").unwrap().is_empty());
        assert!(ExtensionColors::parse("[]").is_err());
    }
}
