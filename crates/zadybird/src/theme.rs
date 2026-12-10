//! The colors of the browser's chrome.
//!
//! The chrome follows the light or dark appearance that the settings ask for, in one of two kinds of theme:
//!
//! - Ladybird's own, as its other frontends draw it, tinted by the color theme chosen in about:settings and accented
//!   with the system's accent color, or the color theme's.
//! - A Zed theme. Zadybird reads the theme files Zed does: the ones in `~/.config/zed/themes`, and the ones Zed's
//!   extensions installed. Each theme of a family is light or dark, and the user picks one for each appearance, as in
//!   Zed's `theme` setting.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui::{App, Hsla, SharedString, WindowAppearance, hsla, rgb, rgba};
use serde::Deserialize;

/// The colors of the browser's chrome.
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
    /// The location bar and other fields.
    pub field: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    /// Menus, popovers and notices, which float over the chrome or the page.
    pub surface: Hsla,
    pub status: Hsla,
    pub warning: Hsla,
}

impl Default for Theme {
    fn default() -> Self {
        Self::ladybird(false, None, rgb(0x0a84ff).into())
    }
}

/// One of Ladybird's color themes, as about:settings names it, made from one base color that is both its tint and its
/// accent. Neutral has neither, and takes the system's accent color.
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
        // Lavender's dark surfaces are less saturated, to stay clear of the violet of private windows.
        "lavender" => (0x7563d4, 0.14),
        _ => return None,
    };
    Some((rgb(color).into(), dark_saturation))
}

/// How saturated the surfaces are in the tint's hue, and the text on them, which takes on only a trace of it.
const SURFACE_TINT_SATURATION: f32 = 0.22;
const INK_TINT_SATURATION: f32 = 0.12;

/// Gives an opaque color the tint's hue at this saturation, keeping its lightness, as Ladybird's color themes do.
fn tint(color: Hsla, tint: Hsla, saturation: f32) -> Hsla {
    if color.a < 1. {
        return color;
    }
    hsla(tint.h, saturation, color.l, color.a)
}

impl Theme {
    /// Ladybird's own chrome, tinted by the color theme named in the settings. `system_accent` is used where the color
    /// theme has no accent of its own.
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
            for ink in [&mut theme.text, &mut theme.muted_text] {
                *ink = tint(*ink, base, INK_TINT_SATURATION);
            }
            theme.accent = base;
            theme.selection = base.opacity(if is_dark { 0.4 } else { 0.3 });
        }
        theme
    }

    /// The chrome of a private window, in the dark violet of Ladybird's, with this theme's accent.
    pub fn private(&self) -> Self {
        // A dark accent would be lost on the violet.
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
            field: rgb(0x1c1430).into(),
            accent,
            selection: accent.opacity(0.4),
            surface: rgb(0x352950).into(),
            status: rgb(0x352950).into(),
            warning: rgb(0xf2a33a).into(),
        }
    }

    /// Makes gpui-component's components, such as the location bar and the menus, look like the rest of the chrome.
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
            // Text on the accent is dark when the accent is light, as some themes' are.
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

/// Which appearance the chrome takes, as the settings' interface theme says.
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

/// A theme the user can pick.
#[derive(Clone, Debug)]
pub struct ThemeEntry {
    pub name: SharedString,
    /// The family it came in, or "Ladybird" for the built-in ones.
    pub family: SharedString,
    pub is_dark: bool,
    /// The colors of a Zed theme. Ladybird's own are made when they are used, from the settings.
    pub colors: Option<Theme>,
}

/// The names of Ladybird's built-in themes, which follow the color theme of the settings.
pub const LADYBIRD_LIGHT: &str = "Ladybird Light";
pub const LADYBIRD_DARK: &str = "Ladybird Dark";

/// Every theme there is to pick from.
pub struct ThemeRegistry {
    pub entries: Vec<ThemeEntry>,
}

impl ThemeRegistry {
    /// The built-in themes, and every Zed theme found on this machine.
    pub fn load() -> Self {
        let mut entries = vec![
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
        ];
        let mut seen: HashMap<SharedString, ()> = HashMap::new();
        for path in zed_theme_files() {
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
                // A theme in the user's own directory wins over one of the same name from an extension.
                if seen.insert(entry.name.clone(), ()).is_none() {
                    entries.push(entry);
                }
            }
        }
        log::info!("Found {} themes", entries.len());
        Self { entries }
    }

    pub fn find(&self, name: &str) -> Option<&ThemeEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }
}

/// Zed's theme files: the user's own first, then those of installed extensions.
fn zed_theme_files() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let mut directories = vec![home.join(".config/zed/themes")];
    if let Ok(extensions) =
        std::fs::read_dir(home.join("Library/Application Support/Zed/extensions/installed"))
    {
        let mut extensions: Vec<PathBuf> = extensions
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path().join("themes"))
            .collect();
        extensions.sort();
        directories.extend(extensions);
    }
    let mut files = Vec::new();
    for directory in directories {
        files.extend(json_files(&directory));
    }
    files
}

fn json_files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    files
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

/// The themes of a Zed theme family file.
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

/// The chrome's colors, from the colors a Zed theme gives Zed's own interface.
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

/// A color as Zed's themes write them: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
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
