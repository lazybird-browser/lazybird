use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoplayPolicy {
    Allow,
    BlockAudio,
    Block,
}

impl AutoplayPolicy {
    pub const ALL: [Self; 3] = [Self::Allow, Self::BlockAudio, Self::Block];

    pub fn label(self) -> &'static str {
        match self {
            Self::Allow => "Allow",
            Self::BlockAudio => "Block audio",
            Self::Block => "Block",
        }
    }

    pub(in crate::engine) fn from_code(code: u32) -> Self {
        match code {
            sys::LB_AUTOPLAY_ALLOW => Self::Allow,
            sys::LB_AUTOPLAY_BLOCK => Self::Block,
            _ => Self::BlockAudio,
        }
    }

    pub(in crate::engine) fn code(self) -> u32 {
        match self {
            Self::Allow => sys::LB_AUTOPLAY_ALLOW,
            Self::BlockAudio => sys::LB_AUTOPLAY_BLOCK_AUDIO,
            Self::Block => sys::LB_AUTOPLAY_BLOCK,
        }
    }
}

/// When a site has no decision, the browser asks the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    /// The grant lasts while the user stays on the site.
    AllowOnce,
    Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SitePermission {
    pub permission: Permission,
    /// `None` when the page asked for the permission and the user did not decide.
    pub decision: Option<PermissionDecision>,
    /// A one-time grant still applies. The user can keep it from the site's settings, but cannot give it there.
    pub one_time_grant_is_live: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedResource {
    pub host: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteSettings {
    pub host: String,
    /// Goes back with each change, so that a change made for this site can't reach another one.
    pub origin: String,
    /// Others on the network can read the connection that the page came over.
    pub insecure: bool,
    pub autoplay: AutoplayPolicy,
    /// The policy for sites without a choice of their own.
    pub default_autoplay: AutoplayPolicy,
    pub autoplay_is_site_choice: bool,
    pub force_dark: bool,
    pub can_force_dark: bool,
    pub content_blocking: bool,
    pub can_toggle_content_blocking: bool,
    pub blocked_resources: Vec<BlockedResource>,
    pub permissions: Vec<SitePermission>,
    /// The site has a choice of its own, and [`Engine::reset_site_settings`] can forget it.
    pub can_reset: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowBookmarksBar {
    #[default]
    Always,
    Never,
    /// While the pointer is near the top of the window.
    OnHover,
    OnNewTabPage,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppearanceSettings {
    pub interface_theme: ThemePreference,
    pub website_color_scheme: ThemePreference,
    /// The name in the settings of one of Ladybird's color themes, such as "neutral" or "harbor". The theme tints the
    /// interface.
    pub color_theme: String,
    pub show_bookmarks_bar: ShowBookmarksBar,
    pub show_home_button: bool,
}

/// The minimum width of a tab in the tab strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HorizontalTabWidth {
    #[default]
    Small,
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabSettings {
    pub horizontal_tab_width: HorizontalTabWidth,
    pub vertical_tabs: bool,
    pub vertical_tabs_expanded: bool,
    pub vertical_tabs_expand_on_hover: bool,
    pub vertical_tabs_on_right: bool,
    /// The open sidebar holds the buttons of the toolbar and the location bar. There is no toolbar row.
    pub everything_in_sidebar: bool,
    /// `None` when the open sidebar has the default width.
    pub vertical_tabs_width: Option<u32>,
    pub restore_previous_session: bool,
}

impl TabSettings {
    pub(in crate::engine) fn from_sys(settings: &sys::LbTabSettings) -> Self {
        let sys::LbTabSettings {
            horizontal_tab_width,
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width,
            restore_previous_session,
        } = *settings;
        Self {
            horizontal_tab_width: match horizontal_tab_width {
                sys::LB_HORIZONTAL_TAB_WIDTH_MEDIUM => HorizontalTabWidth::Medium,
                sys::LB_HORIZONTAL_TAB_WIDTH_LARGE => HorizontalTabWidth::Large,
                _ => HorizontalTabWidth::Small,
            },
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width: (vertical_tabs_width != 0).then_some(vertical_tabs_width),
            restore_previous_session,
        }
    }

    pub(in crate::engine) fn to_sys(self) -> sys::LbTabSettings {
        let Self {
            horizontal_tab_width,
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width,
            restore_previous_session,
        } = self;
        sys::LbTabSettings {
            horizontal_tab_width: match horizontal_tab_width {
                HorizontalTabWidth::Small => sys::LB_HORIZONTAL_TAB_WIDTH_SMALL,
                HorizontalTabWidth::Medium => sys::LB_HORIZONTAL_TAB_WIDTH_MEDIUM,
                HorizontalTabWidth::Large => sys::LB_HORIZONTAL_TAB_WIDTH_LARGE,
            },
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width: vertical_tabs_width.unwrap_or(0),
            restore_previous_session,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchEngine {
    pub name: String,
    pub has_suggestions: bool,
}

/// A filter list of the content blocker that comes with Ladybird.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterList {
    pub identifier: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

/// The settings that the welcome screen shows, besides the appearance and tab settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WelcomeSettings {
    pub first_run_complete: bool,
    pub search_engines: Vec<SearchEngine>,
    /// `None` when the location bar does not search.
    pub search_engine: Option<String>,
    pub search_suggestions: bool,
    pub content_blocking: bool,
    /// The lists that come with Ladybird, without those for one language.
    pub filter_lists: Vec<FilterList>,
}
