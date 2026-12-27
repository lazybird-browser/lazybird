use super::*;

pub(super) unsafe extern "C" fn on_welcome_settings_changed(
    context: *mut c_void,
    settings: *const sys::LbWelcomeSettings,
) {
    // SAFETY: The engine calls back with its context and settings. Their strings and lists are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    // SAFETY: As above.
    let (engines, lists, search_engine) = unsafe {
        (
            slice_or_empty(settings.search_engines, settings.search_engine_count),
            slice_or_empty(settings.filter_lists, settings.filter_list_count),
            lb_string(settings.search_engine),
        )
    };
    let search_engines = engines
        .iter()
        .map(|engine| SearchEngine {
            // SAFETY: As above.
            name: unsafe { lb_string(engine.name) }.unwrap_or_default(),
            has_suggestions: engine.has_suggestions,
        })
        .collect();
    let filter_lists = lists
        .iter()
        // SAFETY: As above.
        .map(|list| unsafe {
            FilterList {
                identifier: lb_string(list.identifier).unwrap_or_default(),
                name: lb_string(list.name).unwrap_or_default(),
                description: lb_string(list.description).unwrap_or_default(),
                enabled: list.enabled,
            }
        })
        .collect();
    shared.send(EngineEvent::WelcomeSettings(WelcomeSettings {
        first_run_complete: settings.first_run_complete,
        search_engines,
        search_engine: search_engine.filter(|name| !name.is_empty()),
        search_suggestions: settings.search_suggestions,
        content_blocking: settings.content_blocking,
        filter_lists,
    }));
}

pub(super) unsafe extern "C" fn on_new_tab_page_changed(context: *mut c_void, url: sys::LbString) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, url) = unsafe { (shared(context), lb_string(url)) };
    shared.send(EngineEvent::NewTabPage(url.unwrap_or_default()));
}

pub(super) unsafe extern "C" fn on_tab_settings_changed(
    context: *mut c_void,
    settings: *const sys::LbTabSettings,
) {
    // SAFETY: The engine calls back with its context and settings that are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    shared.send(EngineEvent::TabSettings(TabSettings::from_sys(settings)));
}

pub(super) unsafe extern "C" fn on_site_settings(
    context: *mut c_void,
    tab: TabId,
    settings: *const sys::LbSiteSettings,
) {
    // SAFETY: The engine calls back with its context and settings. Their strings and arrays are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    if !settings.has_site {
        shared.send(EngineEvent::SiteSettings(tab, None));
        return;
    }
    let blocked_resources = if settings.blocked_resources.is_null() {
        &[][..]
    } else {
        // SAFETY: The settings have `blocked_resource_count` blocked resources.
        unsafe {
            slice::from_raw_parts(settings.blocked_resources, settings.blocked_resource_count)
        }
    };
    let permissions = if settings.permissions.is_null() {
        &[][..]
    } else {
        // SAFETY: The settings have `permission_count` permissions.
        unsafe { slice::from_raw_parts(settings.permissions, settings.permission_count) }
    };
    let site_settings = SiteSettings {
        // SAFETY: The string is valid for the call.
        host: unsafe { lb_string(settings.host) }.unwrap_or_default(),
        // SAFETY: The string is valid for the call.
        origin: unsafe { lb_string(settings.origin) }.unwrap_or_default(),
        insecure: settings.insecure,
        autoplay: AutoplayPolicy::from_code(settings.autoplay),
        default_autoplay: AutoplayPolicy::from_code(settings.default_autoplay),
        autoplay_is_site_choice: settings.autoplay_is_site_choice,
        force_dark: settings.force_dark,
        can_force_dark: settings.can_force_dark,
        content_blocking: settings.content_blocking,
        can_toggle_content_blocking: settings.can_toggle_content_blocking,
        blocked_resources: blocked_resources
            .iter()
            .map(|resource| BlockedResource {
                // SAFETY: The strings are valid for the call.
                host: unsafe { lb_string(resource.host) }.unwrap_or_default(),
                kind: unsafe { lb_string(resource.kind) }.unwrap_or_default(),
            })
            .collect(),
        permissions: permissions
            .iter()
            .map(|permission| SitePermission {
                permission: match permission.permission {
                    sys::LB_PERMISSION_CAMERA => Permission::Camera,
                    sys::LB_PERMISSION_MICROPHONE => Permission::Microphone,
                    sys::LB_PERMISSION_NOTIFICATIONS => Permission::Notifications,
                    _ => Permission::Geolocation,
                },
                decision: match permission.decision {
                    sys::LB_PERMISSION_DECISION_ALLOW => Some(PermissionDecision::Allow),
                    sys::LB_PERMISSION_DECISION_ALLOW_ONCE => Some(PermissionDecision::AllowOnce),
                    sys::LB_PERMISSION_DECISION_BLOCK => Some(PermissionDecision::Block),
                    _ => None,
                },
                one_time_grant_is_live: permission.one_time_grant_is_live,
            })
            .collect(),
        can_reset: settings.can_reset,
    };
    shared.send(EngineEvent::SiteSettings(tab, Some(site_settings)));
}

pub(super) unsafe extern "C" fn on_devtools_changed(
    context: *mut c_void,
    enabled: bool,
    port: u16,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::DevToolsChanged(enabled.then_some(port)));
}

pub(super) unsafe extern "C" fn on_appearance_settings_changed(
    context: *mut c_void,
    settings: *const sys::LbAppearanceSettings,
) {
    // SAFETY: The engine calls back with its context and settings. Their strings are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    let theme_preference = |value| match value {
        sys::LB_THEME_PREFERENCE_LIGHT => ThemePreference::Light,
        sys::LB_THEME_PREFERENCE_DARK => ThemePreference::Dark,
        _ => ThemePreference::System,
    };
    let settings = AppearanceSettings {
        interface_theme: theme_preference(settings.interface_theme),
        website_color_scheme: theme_preference(settings.website_color_scheme),
        // SAFETY: The string is valid for the call.
        color_theme: unsafe { lb_string(settings.color_theme) }.unwrap_or_default(),
        show_bookmarks_bar: match settings.show_bookmarks_bar {
            sys::LB_SHOW_BOOKMARKS_BAR_NEVER => ShowBookmarksBar::Never,
            sys::LB_SHOW_BOOKMARKS_BAR_ON_HOVER => ShowBookmarksBar::OnHover,
            sys::LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE => ShowBookmarksBar::OnNewTabPage,
            _ => ShowBookmarksBar::Always,
        },
        show_home_button: settings.show_home_button,
    };
    shared.send(EngineEvent::AppearanceSettings(settings));
}
