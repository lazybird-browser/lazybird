use std::rc::Rc;

use gpui::{SharedString, Window, prelude::*};

use super::{Browser, Privacy, window_is_dark};
use crate::{
    engine::{TabId, system_accent_color},
    extension_colors::{BarThemes, ExtensionColors},
    hub::Hub,
    theme::{LADYBIRD_DARK, LADYBIRD_LIGHT, Theme, ThemeRegistry, appearance_is_dark},
};

impl Browser {
    pub(super) fn appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The user can change the accent color together with the appearance.
        self.system_accent = system_accent_color();
        if let Some(engine) = &self.engine {
            engine.set_system_appearance(window_is_dark(window));
        }
        self.update_theme(window, cx);
    }

    pub(super) fn chrome_is_dark(&self, window: &Window) -> bool {
        appearance_is_dark(
            self.appearance_settings.interface_theme,
            window.appearance(),
        )
    }

    pub(super) fn chosen_theme_name(&self, window: &Window) -> SharedString {
        let ui_state = self.ui_state.borrow();
        if self.chrome_is_dark(window) {
            ui_state
                .dark_theme
                .clone()
                .unwrap_or_else(|| LADYBIRD_DARK.into())
                .into()
        } else {
            ui_state
                .light_theme
                .clone()
                .unwrap_or_else(|| LADYBIRD_LIGHT.into())
                .into()
        }
    }

    /// When no theme has this name, or the theme has no colors, returns Ladybird's own theme.
    pub(super) fn theme_named(&self, name: &str, window: &Window) -> Theme {
        let is_dark = self.chrome_is_dark(window);
        let entry = self.themes.find(name);
        match entry.and_then(|entry| entry.colors) {
            Some(colors) => colors,
            None => Theme::ladybird(
                entry.map_or(is_dark, |entry| entry.is_dark),
                Some(&self.appearance_settings.color_theme),
                self.system_accent,
            ),
        }
    }

    pub fn update_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = match self.previewed_theme() {
            Some(previewed) => previewed,
            None => {
                let name = self.chosen_theme_name(window);
                self.theme_named(&name, window)
            }
        };
        self.set_theme(theme, cx);
    }

    /// The color that the page area shows where the tab's page has no frame, as while the page grows with the window.
    /// Until the engine reports the page's color, the canvas color of Ladybird's light or dark pages.
    pub(super) fn page_background(&self, tab: TabId) -> gpui::Hsla {
        let reported = if self.extension_popup_tab() == Some(tab) {
            self.extension_buttons.popup_background
        } else if let Some(sidebar) = self
            .extension_sidebars
            .sidebars
            .iter()
            .find(|sidebar| sidebar.tab == tab)
        {
            sidebar.background
        } else {
            self.tabs
                .iter()
                .find(|candidate| candidate.id == tab)
                .and_then(|tab| tab.page_background)
        };
        reported.unwrap_or_else(|| {
            if self.theme.is_dark {
                gpui::rgb(0x1c1c1e).into()
            } else {
                gpui::white()
            }
        })
    }

    pub fn set_themes(&mut self, themes: Rc<ThemeRegistry>) {
        self.themes = themes;
    }

    /// The theme becomes the one for the appearance that the chrome is in, in every window.
    pub fn keep_theme(&mut self, name: &str, window: &Window, cx: &mut Context<Self>) {
        let name = Some(name.to_owned());
        if self.chrome_is_dark(window) {
            self.ui_state.borrow_mut().dark_theme = name;
        } else {
            self.ui_state.borrow_mut().light_theme = name;
        }
        self.save_ui_state(cx);
        // The other windows take the theme too. This window is in an update, so defer the update of the other windows.
        cx.defer(Hub::update_themes);
    }

    /// An empty set of colors gives the bars back the window's theme.
    pub(super) fn extension_colors_changed(
        &mut self,
        colors: ExtensionColors,
        cx: &mut Context<Self>,
    ) {
        self.extension_colors = colors;
        self.bars = self.bar_themes();
        let (theme, field) = (self.theme, self.bars.address_field);
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_theme(theme, field, cx)
        });
        cx.notify();
    }

    /// Extensions don't color private windows, so that one always looks private.
    fn bar_themes(&self) -> BarThemes {
        let colors = &self.extension_colors;
        if colors.is_empty() || self.privacy.is_private() {
            return self.theme.into();
        }
        let theme = match colors.is_dark() {
            Some(is_dark) if is_dark != self.theme.is_dark => Theme::ladybird(
                is_dark,
                Some(&self.appearance_settings.color_theme),
                self.system_accent,
            ),
            _ => self.theme,
        };
        colors.bar_themes(theme)
    }

    pub(super) fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        // A private window is always violet, as Ladybird's private windows are.
        let theme = match self.privacy {
            Privacy::Normal => theme,
            Privacy::Private => theme.private(),
        };
        self.theme = theme;
        self.bars = self.bar_themes();
        theme.apply_to_components(cx);
        self.sync_theme_picker_colors(theme, cx);
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_theme(theme, self.bars.address_field, cx)
        });
        self.recolor_reader_views();
        cx.notify();
    }
}
