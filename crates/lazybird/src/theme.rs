//! The chrome follows the light or dark appearance that the settings ask for. It uses one of two kinds of theme:
//!
//! - Ladybird's own theme, as Ladybird's other frontends draw it. The color theme from about:settings tints it. The
//!   accent is the color of the color theme, or the system accent color.
//! - A Zed theme. Lazybird reads Zed's theme files from its own themes directory, apart from Zed's: the user's own
//!   files, and those of the Zed extensions that the theme picker installed. Each theme in a family is light or dark.
//!   The user picks one theme for each appearance, as in Zed's `theme` setting.

use std::collections::{HashMap, HashSet};

use gpui::{App, Hsla, SharedString, WindowAppearance, hsla, rgb, rgba};
use serde::Deserialize;

use crate::zed_themes::ThemeStore;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub is_dark: bool,
    /// The toolbar and the bookmarks bar.
    pub chrome: Hsla,
    pub sidebar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted_text: Hsla,
    pub hover: Hsla,
    /// The active tab.
    pub selected: Hsla,
    /// The title of the active tab.
    pub selected_text: Hsla,
    /// The location bar and the other fields.
    pub field: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    /// Menus, popovers, and notices. They float over the chrome or the page.
    pub surface: Hsla,
    pub status: Hsla,
    pub warning: Hsla,
}

impl Default for Theme {
    fn default() -> Self {
        Self::ladybird(false, None, rgb(0x0a84ff).into())
    }
}

/// `name` is the name of a Ladybird color theme in about:settings. Each color theme has one base color for its tint and
/// its accent. "neutral" has no base color, so the system accent color applies.
fn color_theme_base(name: &str) -> Option<(Hsla, f32)> {
    let (color, dark_saturation) = match name {
        "harbor" => (0x2f6fd6, SURFACE_TINT_SATURATION),
        "glacier" => (0x1798b8, SURFACE_TINT_SATURATION),
        "lagoon" => (0x12957f, SURFACE_TINT_SATURATION),
        "moss" => (0x3b8f3e, SURFACE_TINT_SATURATION),
        "saffron" => (0xc99500, SURFACE_TINT_SATURATION),
        "copper" => (0xd0631c, SURFACE_TINT_SATURATION),
        "cherry" => (0xd1344b, SURFACE_TINT_SATURATION),
        "blossom" => (0xd2459a, SURFACE_TINT_SATURATION),
        // Private windows are violet. So the dark surfaces of lavender are less saturated, to look different.
        "lavender" => (0x7563d4, 0.14),
        _ => return None,
    };
    Some((rgb(color).into(), dark_saturation))
}

/// Ladybird's color themes, in the order of about:settings.
pub const COLOR_THEMES: [&str; 10] = [
    "neutral", "harbor", "glacier", "lagoon", "moss", "saffron", "copper", "cherry", "blossom",
    "lavender",
];

/// `None` for "neutral", whose accent is the system's.
pub fn color_theme_accent(name: &str) -> Option<Hsla> {
    color_theme_base(name).map(|(color, _)| color)
}

const SURFACE_TINT_SATURATION: f32 = 0.22;
const INK_TINT_SATURATION: f32 = 0.12;

/// Ladybird's color themes change the hue and saturation of a color and keep its lightness.
fn tint(color: Hsla, tint: Hsla, saturation: f32) -> Hsla {
    if color.a < 1. {
        return color;
    }
    hsla(tint.h, saturation, color.l, color.a)
}

impl Theme {
    /// `system_accent` is the accent when `color_theme` names no color theme with an accent, such as "neutral".
    pub fn ladybird(is_dark: bool, color_theme: Option<&str>, system_accent: Hsla) -> Self {
        let mut theme = if is_dark {
            Self {
                is_dark,
                chrome: rgb(0x2e2e31).into(),
                sidebar: rgb(0x232326).into(),
                border: rgb(0x3d3d42).into(),
                text: rgb(0xf2f2f5).into(),
                muted_text: rgb(0xacacb4).into(),
                hover: rgba(0xffffff14).into(),
                selected: rgb(0x3a3a3e).into(),
                selected_text: rgb(0xf2f2f5).into(),
                field: rgb(0x1c1c1e).into(),
                accent: system_accent,
                selection: system_accent.opacity(0.4),
                surface: rgb(0x333336).into(),
                status: rgb(0x333336).into(),
                warning: rgb(0xf2a33a).into(),
            }
        } else {
            Self {
                is_dark,
                chrome: rgb(0xf4f4f6).into(),
                sidebar: rgb(0xe6e6ea).into(),
                border: rgb(0xd2d2d6).into(),
                text: rgb(0x1d1d1f).into(),
                muted_text: rgb(0x5d5d64).into(),
                hover: rgba(0x0000000f).into(),
                selected: rgb(0xffffff).into(),
                selected_text: rgb(0x1d1d1f).into(),
                field: rgb(0xffffff).into(),
                accent: system_accent,
                selection: system_accent.opacity(0.3),
                surface: rgb(0xfbfbfc).into(),
                status: rgb(0xfbfbfc).into(),
                warning: rgb(0xb25d00).into(),
            }
        };
        if let Some((base, dark_saturation)) = color_theme.and_then(color_theme_base) {
            let saturation = if is_dark {
                dark_saturation
            } else {
                SURFACE_TINT_SATURATION
            };
            for surface in [
                &mut theme.chrome,
                &mut theme.sidebar,
                &mut theme.border,
                &mut theme.selected,
                &mut theme.field,
                &mut theme.surface,
                &mut theme.status,
            ] {
                *surface = tint(*surface, base, saturation);
            }
            for ink in [
                &mut theme.text,
                &mut theme.selected_text,
                &mut theme.muted_text,
            ] {
                *ink = tint(*ink, base, INK_TINT_SATURATION);
            }
            theme.accent = base;
            theme.selection = base.opacity(if is_dark { 0.4 } else { 0.3 });
        }
        theme
    }

    /// Ladybird's private windows are dark violet, so these are too. The accent comes from this theme.
    pub fn private(&self) -> Self {
        // A dark accent is hard to see on the violet.
        let accent = if self.accent.l < 0.45 {
            rgb(0xa58bff).into()
        } else {
            self.accent
        };
        Self {
            is_dark: true,
            chrome: rgb(0x2f2347).into(),
            sidebar: rgb(0x251b3a).into(),
            border: rgb(0x4a3d63).into(),
            text: rgb(0xf3f0fa).into(),
            muted_text: rgb(0xb3aac4).into(),
            hover: rgba(0xffffff12).into(),
            selected: rgb(0x3b2e55).into(),
            selected_text: rgb(0xf3f0fa).into(),
            field: rgb(0x1c1430).into(),
            accent,
            selection: accent.opacity(0.4),
            surface: rgb(0x352950).into(),
            status: rgb(0x352950).into(),
            warning: rgb(0xf2a33a).into(),
        }
    }

    /// The theme for what is on the active tab.
    pub fn on_selected(self) -> Self {
        if self.selected_text == self.text {
            return self;
        }
        Self {
            text: self.selected_text,
            muted_text: self.selected_text.opacity(0.8),
            ..self
        }
    }

    pub fn apply_to_components(&self, cx: &mut App) {
        let theme = *self;
        let mode = if theme.is_dark {
            gpui_component::ThemeMode::Dark
        } else {
            gpui_component::ThemeMode::Light
        };
        gpui_component::Theme::change(mode, None, cx);
        gpui_component::Theme::update(cx, |components| {
            let colors = &mut components.colors;
            colors.background = theme.chrome;
            colors.foreground = theme.text;
            colors.border = theme.border;
            colors.input = theme.border;
            colors.ring = theme.accent;
            colors.caret = theme.accent;
            colors.selection = theme.selection;
            colors.muted = theme.hover;
            colors.muted_foreground = theme.muted_text;
            colors.popover = theme.surface;
            colors.popover_foreground = theme.text;
            colors.accent = theme.hover;
            colors.accent_foreground = theme.text;
            colors.list = theme.surface;
            colors.list_hover = theme.hover;
            colors.list_active = theme.accent.opacity(0.18);
            colors.list_active_border = theme.accent;
            // Some themes have a light accent. Text on a light accent must be dark.
            let on_accent = if theme.accent.l > 0.65 {
                gpui::black()
            } else {
                gpui::white()
            };
            colors.primary = theme.accent;
            colors.primary_hover = theme.accent.opacity(0.9);
            colors.primary_active = theme.accent.opacity(0.8);
            colors.primary_foreground = on_accent;
            colors.button_primary = theme.accent;
            colors.button_primary_hover = theme.accent.opacity(0.9);
            colors.button_primary_active = theme.accent.opacity(0.8);
            colors.button_primary_foreground = on_accent;
            colors.button = theme.hover;
            colors.button_hover = theme.selected;
            colors.button_active = theme.selected;
            colors.button_foreground = theme.text;
            colors.secondary = theme.hover;
            colors.secondary_hover = theme.selected;
            colors.secondary_active = theme.selected;
            colors.secondary_foreground = theme.text;
            colors.link = theme.accent;
            colors.warning = theme.warning;
            colors.sidebar = theme.sidebar;
            colors.sidebar_foreground = theme.text;
            colors.sidebar_border = theme.border;
            colors.title_bar = theme.chrome;
            colors.title_bar_border = theme.border;
            colors.overlay = gpui::black().opacity(if theme.is_dark { 0.5 } else { 0.2 });
        });
    }
}

pub fn appearance_is_dark(
    preference: crate::engine::ThemePreference,
    system: WindowAppearance,
) -> bool {
    match preference {
        crate::engine::ThemePreference::Light => false,
        crate::engine::ThemePreference::Dark => true,
        crate::engine::ThemePreference::System => matches!(
            system,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

#[derive(Clone, Debug)]
pub struct ThemeEntry {
    pub name: SharedString,
    /// The name of the Zed theme family, or "Ladybird" for a built-in theme.
    pub family: SharedString,
    pub is_dark: bool,
    /// `None` for a built-in theme. The browser makes its colors from the settings when it uses the theme.
    pub colors: Option<Theme>,
}

/// The built-in themes follow the color theme of the settings.
pub const LADYBIRD_LIGHT: &str = "Ladybird Light";
pub const LADYBIRD_DARK: &str = "Ladybird Dark";

pub struct ThemeRegistry {
    pub entries: Vec<ThemeEntry>,
}

impl ThemeRegistry {
    /// Ladybird's own themes only.
    pub fn builtin() -> Self {
        Self {
            entries: vec![
                ThemeEntry {
                    name: LADYBIRD_LIGHT.into(),
                    family: "Ladybird".into(),
                    is_dark: false,
                    colors: None,
                },
                ThemeEntry {
                    name: LADYBIRD_DARK.into(),
                    family: "Ladybird".into(),
                    is_dark: true,
                    colors: None,
                },
            ],
        }
    }

    /// Ladybird's own themes, and those in Lazybird's themes directory.
    pub fn load(store: Option<&ThemeStore>) -> Self {
        let mut registry = Self::builtin();
        let mut seen: HashSet<SharedString> = registry
            .entries
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        for path in store.map(ThemeStore::theme_files).unwrap_or_default() {
            let family = match std::fs::read_to_string(&path)
                .map_err(anyhow::Error::from)
                .and_then(|contents| parse_zed_theme_family(&contents))
            {
                Ok(family) => family,
                Err(error) => {
                    log::warn!("Skipping the theme file {}: {error:#}", path.display());
                    continue;
                }
            };
            for entry in family {
                // The first theme of a name wins. The user's own files come first.
                if seen.insert(entry.name.clone()) {
                    registry.entries.push(entry);
                }
            }
        }
        log::info!("Found {} themes", registry.entries.len());
        registry
    }

    pub fn find(&self, name: &str) -> Option<&ThemeEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }
}

#[derive(Deserialize)]
struct ZedThemeFamily {
    name: String,
    themes: Vec<ZedTheme>,
}

#[derive(Deserialize)]
struct ZedTheme {
    name: String,
    appearance: String,
    style: HashMap<String, serde_json::Value>,
}

pub fn parse_zed_theme_family(contents: &str) -> anyhow::Result<Vec<ThemeEntry>> {
    let family: ZedThemeFamily = serde_json::from_str(contents)?;
    Ok(family
        .themes
        .into_iter()
        .map(|theme| {
            let is_dark = theme.appearance == "dark";
            ThemeEntry {
                name: theme.name.into(),
                family: family.name.clone().into(),
                is_dark,
                colors: Some(colors_of_zed_theme(&theme.style, is_dark)),
            }
        })
        .collect())
}

fn colors_of_zed_theme(style: &HashMap<String, serde_json::Value>, is_dark: bool) -> Theme {
    let color = |keys: &[&str]| -> Option<Hsla> {
        keys.iter().find_map(|key| {
            style
                .get(*key)
                .and_then(|value| value.as_str())
                .and_then(parse_hex_color)
        })
    };
    let player_color = |field: &str| -> Option<Hsla> {
        style
            .get("players")?
            .as_array()?
            .first()?
            .get(field)?
            .as_str()
            .and_then(parse_hex_color)
    };

    let fallback = Theme::ladybird(is_dark, None, rgb(0x0a84ff).into());
    let background = color(&["background"]).unwrap_or(fallback.chrome);
    let accent = color(&["text.accent", "icon.accent"])
        .or_else(|| player_color("cursor"))
        .or_else(|| color(&["border.focused"]))
        .unwrap_or(fallback.accent);
    Theme {
        is_dark,
        chrome: color(&["title_bar.background", "tab_bar.background"]).unwrap_or(background),
        sidebar: color(&["panel.background", "surface.background"]).unwrap_or(background),
        border: color(&["border", "border.variant"]).unwrap_or(fallback.border),
        text: color(&["text"]).unwrap_or(fallback.text),
        muted_text: color(&["text.muted"]).unwrap_or(fallback.muted_text),
        hover: color(&["ghost_element.hover", "element.hover"]).unwrap_or(fallback.hover),
        selected: color(&[
            "ghost_element.selected",
            "element.selected",
            "tab.active_background",
        ])
        .unwrap_or(fallback.selected),
        selected_text: color(&["text"]).unwrap_or(fallback.text),
        field: color(&["editor.background", "element.background"]).unwrap_or(fallback.field),
        accent,
        selection: player_color("selection")
            .or_else(|| color(&["element.selected"]))
            .unwrap_or(accent.opacity(0.3)),
        surface: color(&["elevated_surface.background", "surface.background"])
            .unwrap_or(fallback.surface),
        status: color(&["elevated_surface.background", "status_bar.background"])
            .unwrap_or(fallback.status),
        warning: color(&["warning"]).unwrap_or(fallback.warning),
    }
}

/// Zed's themes write colors as `#rgb`, `#rgba`, `#rrggbb`, or `#rrggbbaa`.
fn parse_hex_color(value: &str) -> Option<Hsla> {
    let hex = value.trim().strip_prefix('#')?;
    let expand = |hex: &str| -> String { hex.chars().flat_map(|c| [c, c]).collect() };
    let hex = match hex.len() {
        3 | 4 => expand(hex),
        6 | 8 => hex.to_owned(),
        _ => return None,
    };
    let value = u32::from_str_radix(&hex, 16).ok()?;
    let value = if hex.len() == 6 {
        (value << 8) | 0xff
    } else {
        value
    };
    Some(rgba(value).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zed_colors() {
        let white: Hsla = rgb(0xffffff).into();
        assert_eq!(parse_hex_color("#ffffff"), Some(white));
        assert_eq!(parse_hex_color("#fff"), Some(white));
        assert_eq!(
            parse_hex_color("#ffffff80").map(|c| (c.a * 255.).round()),
            Some(128.)
        );
        assert_eq!(parse_hex_color("ffffff"), None);
        assert_eq!(parse_hex_color("#12345"), None);
    }

    #[test]
    fn reads_a_zed_theme_family() {
        let family = r##"{
            "$schema": "https://zed.dev/schema/themes/v0.2.0.json",
            "name": "Test",
            "author": "Someone",
            "themes": [{
                "name": "Test Dark",
                "appearance": "dark",
                "style": {
                    "background": "#101010",
                    "text": "#eeeeee",
                    "border": "#333333",
                    "players": [{ "cursor": "#ff0000ff", "selection": "#ff00003d" }],
                    "syntax": { "comment": { "color": "#777777" } }
                }
            }]
        }"##;
        let entries = parse_zed_theme_family(family).unwrap();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.name, "Test Dark");
        assert!(entry.is_dark);
        let colors = entry.colors.unwrap();
        assert_eq!(colors.chrome, parse_hex_color("#101010").unwrap());
        assert_eq!(colors.accent, parse_hex_color("#ff0000").unwrap());
    }

    #[test]
    fn reads_the_themes_in_lazybirds_directory() {
        let directory = tempfile::tempdir().unwrap();
        let family = |name: &str| {
            format!(
                r#"{{"name": "{name}", "themes": [{{"name": "{name}", "appearance": "light", "style": {{}}}}]}}"#
            )
        };
        std::fs::write(directory.path().join("mine.json"), family("Mine")).unwrap();
        std::fs::write(directory.path().join("broken.json"), "{").unwrap();
        let registry = ThemeRegistry::load(Some(&ThemeStore::new(directory.path().into())));
        let names: Vec<&str> = registry
            .entries
            .iter()
            .map(|entry| entry.name.as_ref())
            .collect();
        assert_eq!(names, [LADYBIRD_LIGHT, LADYBIRD_DARK, "Mine"]);
        assert_eq!(ThemeRegistry::load(None).entries.len(), 2);
    }

    #[test]
    fn color_themes_tint_ladybirds_chrome() {
        let accent: Hsla = rgb(0x0a84ff).into();
        let neutral = Theme::ladybird(false, Some("neutral"), accent);
        assert_eq!(neutral.accent, accent);
        let moss = Theme::ladybird(false, Some("moss"), accent);
        assert_ne!(moss.accent, accent);
        assert!((moss.chrome.l - neutral.chrome.l).abs() < 0.01);
        assert!((moss.chrome.s - SURFACE_TINT_SATURATION).abs() < 0.01);
    }
}
