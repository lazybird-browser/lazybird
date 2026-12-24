use super::*;

pub(super) fn callbacks(context: *mut c_void) -> sys::LbCallbacks {
    sys::LbCallbacks {
        context,
        ready: on_ready,
        tab_opened: on_tab_opened,
        tab_closed: on_tab_closed,
        title_changed: on_title_changed,
        url_changed: on_url_changed,
        loading_changed: on_loading_changed,
        navigation_changed: on_navigation_changed,
        frame: on_frame,
        favicon_changed: on_favicon_changed,
        cursor_changed: on_cursor_changed,
        link_hovered: on_link_hovered,
        remote_layer_changed: on_remote_layer_changed,
        context_menu: on_context_menu,
        select_dropdown: on_select_dropdown,
        select_dropdown_closed: on_select_dropdown_closed,
        choose_save_path: on_choose_save_path,
        download_finished: on_download_finished,
        error: on_error,
        appearance_settings_changed: on_appearance_settings_changed,
        dialog: on_dialog,
        file_picker: on_file_picker,
        date_picker: on_date_picker,
        color_picker: on_color_picker,
        suggestions: on_suggestions,
        top_sites: on_top_sites,
        choose_extension_file: on_choose_extension_file,
        extension_prompt: on_extension_prompt,
        notice: on_notice,
        tab_settings_changed: on_tab_settings_changed,
        swipe_available: on_swipe_available,
        find_result: on_find_result,
        script_result: on_script_result,
        download_changed: on_download_changed,
        download_removed: on_download_removed,
        permission_prompt: on_permission_prompt,
        permission_prompt_cancelled: on_permission_prompt_cancelled,
        input_method_state: on_input_method_state,
        zoom_changed: on_zoom_changed,
        validation_message: on_validation_message,
        tooltip_changed: on_tooltip_changed,
        tab_indicators_changed: on_tab_indicators_changed,
        external_url_confirmation: on_external_url_confirmation,
        paste_confirmation: on_paste_confirmation,
        paste_confirmation_cancelled: on_paste_confirmation_cancelled,
        devtools_changed: on_devtools_changed,
        passkey_prompt: on_passkey_prompt,
        passkey_phone_state: on_passkey_phone_state,
        passkey_prompt_dismissed: on_passkey_prompt_dismissed,
        site_settings: on_site_settings,
        screenshot: on_screenshot,
        tab_discarded: on_tab_discarded,
        open_downloaded_file: on_open_downloaded_file,
        read_clipboard: on_read_clipboard,
        write_clipboard: on_write_clipboard,
        image_cursor_changed: on_image_cursor_changed,
        tab_preview: on_tab_preview,
        extension_actions_changed: on_extension_actions_changed,
        extension_popup: on_extension_popup,
        window_request: on_window_request,
        page_background_changed: on_page_background_changed,
        picture_in_picture: on_picture_in_picture,
        session_history: on_session_history,
        show_tab: on_show_tab,
        display_sharing_changed: on_display_sharing_changed,
        new_tab_page_changed: on_new_tab_page_changed,
        activate_tab: on_activate_tab,
        authentication: on_authentication,
        authentication_cancelled: on_authentication_cancelled,
        dictionary_lookup: on_dictionary_lookup,
        pointer_lock_changed: on_pointer_lock_changed,
        extension_sidebar_opened: on_extension_sidebar_opened,
        extension_sidebar_visibility: on_extension_sidebar_visibility,
        extension_sidebar_closed: on_extension_sidebar_closed,
        extension_sidebars_changed: on_extension_sidebars_changed,
        accessibility_tree: on_accessibility_tree,
        accessibility_focus: on_accessibility_focus,
        accessibility_announcement: on_accessibility_announcement,
        welcome_settings_changed: on_welcome_settings_changed,
    }
}

unsafe extern "C" fn on_welcome_settings_changed(
    context: *mut c_void,
    settings: *const sys::LbWelcomeSettings,
) {
    // SAFETY: The engine calls back with its context and settings. Their strings and lists are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    // SAFETY: As above.
    let (engines, lists, search_engine) = unsafe {
        (
            raw_slice(settings.search_engines, settings.search_engine_count),
            raw_slice(settings.filter_lists, settings.filter_list_count),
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

unsafe extern "C" fn on_accessibility_tree(
    context: *mut c_void,
    tab: TabId,
    whole_tree: bool,
    root: i64,
    nodes: *const sys::LbAccessibilityNode,
    node_count: usize,
    removed: *const i64,
    removed_count: usize,
) {
    // SAFETY: The engine calls back with its context, and with `node_count` nodes and `removed_count` IDs that are valid
    // for the call.
    let (shared, nodes, removed) = unsafe {
        (
            shared(context),
            raw_slice(nodes, node_count),
            raw_slice(removed, removed_count),
        )
    };
    let nodes = nodes
        .iter()
        // SAFETY: As above. Each node's strings and child IDs are valid for the call.
        .map(|node| unsafe { accessibility_node(node) })
        .collect();
    shared.send(EngineEvent::AccessibilityTree(
        tab,
        AccessibilityTreeUpdate {
            whole_tree,
            root,
            nodes,
            removed: removed.to_vec(),
        },
    ));
}

/// # Safety
///
/// The node's strings and child IDs must be valid.
unsafe fn accessibility_node(node: &sys::LbAccessibilityNode) -> AccessibilityNode {
    let string = |string: sys::LbString| {
        // SAFETY: The caller passes valid strings.
        unsafe { lb_string(string) }.unwrap_or_default()
    };
    let tristate = |state: u8| match state {
        sys::LB_ACCESSIBILITY_TRISTATE_OFF => Some(Tristate::Off),
        sys::LB_ACCESSIBILITY_TRISTATE_ON => Some(Tristate::On),
        sys::LB_ACCESSIBILITY_TRISTATE_MIXED => Some(Tristate::Mixed),
        _ => None,
    };
    let positive = |value: i32| u32::try_from(value).ok().filter(|value| *value > 0);
    let index = |value: i32| u32::try_from(value).ok();
    let has = |bit: u32| node.states & bit != 0;
    AccessibilityNode {
        id: node.id,
        // SAFETY: The caller passes valid child IDs.
        children: unsafe { raw_slice(node.child_ids, node.child_count) }.to_vec(),
        role: string(node.role),
        name: string(node.name),
        description: string(node.description),
        value: string(node.value),
        url: string(node.url),
        keybinding: string(node.keybinding),
        bounds: (node.x != 0 || node.y != 0 || node.width != 0 || node.height != 0).then(|| {
            AccessibilityBounds {
                x: node.x.into(),
                y: node.y.into(),
                width: node.width.into(),
                height: node.height.into(),
            }
        }),
        states: AccessibilityStates {
            disabled: has(sys::LB_ACCESSIBILITY_DISABLED),
            selected: has(sys::LB_ACCESSIBILITY_SELECTED),
            editable: has(sys::LB_ACCESSIBILITY_EDITABLE),
            multi_line: has(sys::LB_ACCESSIBILITY_MULTI_LINE),
            password: has(sys::LB_ACCESSIBILITY_PASSWORD),
            read_only: has(sys::LB_ACCESSIBILITY_READ_ONLY),
            required: has(sys::LB_ACCESSIBILITY_REQUIRED),
            invalid: has(sys::LB_ACCESSIBILITY_INVALID),
            multi_selectable: has(sys::LB_ACCESSIBILITY_MULTI_SELECTABLE),
            visited: has(sys::LB_ACCESSIBILITY_VISITED),
        },
        checked: tristate(node.checked),
        expanded: tristate(node.expanded).map(|state| state != Tristate::Off),
        pressed: tristate(node.pressed),
        heading_level: positive(node.heading_level),
        hierarchical_level: positive(node.hierarchical_level),
        numeric_value: node.has_numeric_value.then_some(node.numeric_value),
        minimum_value: node.has_minimum_value.then_some(node.minimum_value),
        maximum_value: node.has_maximum_value.then_some(node.maximum_value),
        value_step: node.has_value_step.then_some(node.value_step),
        table_row_count: index(node.table_row_count),
        table_column_count: index(node.table_column_count),
        table_row_index: index(node.table_row_index),
        cell_column_index: index(node.cell_column_index),
        row_span: positive(node.row_span).unwrap_or(1),
        column_span: positive(node.column_span).unwrap_or(1),
    }
}

/// # Safety
///
/// `items` must point to `count` items, or be null.
unsafe fn raw_slice<'a, T>(items: *const T, count: usize) -> &'a [T] {
    if items.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: The caller passes `count` items.
        unsafe { slice::from_raw_parts(items, count) }
    }
}

unsafe extern "C" fn on_accessibility_focus(context: *mut c_void, tab: TabId, node: i64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::AccessibilityFocus { tab, node });
}

unsafe extern "C" fn on_accessibility_announcement(
    context: *mut c_void,
    tab: TabId,
    text: sys::LbString,
    assertive: bool,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, text) = unsafe { (shared(context), lb_string(text)) };
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return;
    };
    shared.send(EngineEvent::AccessibilityAnnouncement {
        tab,
        text,
        assertive,
    });
}

unsafe extern "C" fn on_extension_sidebar_opened(
    context: *mut c_void,
    window: WindowId,
    tab: TabId,
    extension_id: sys::LbString,
    name: sys::LbString,
) {
    // SAFETY: The engine calls back with its context. The strings are valid for the call.
    let (shared, extension_id, name) =
        unsafe { (shared(context), lb_string(extension_id), lb_string(name)) };
    shared.send(EngineEvent::ExtensionSidebarOpened {
        window,
        tab,
        extension_id: extension_id.unwrap_or_default(),
        name: name.unwrap_or_default(),
    });
}

unsafe extern "C" fn on_extension_sidebar_visibility(
    context: *mut c_void,
    tab: TabId,
    visible: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ExtensionSidebarVisibility { tab, visible });
}

unsafe extern "C" fn on_extension_sidebar_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ExtensionSidebarClosed(tab));
}

unsafe extern "C" fn on_extension_sidebars_changed(
    context: *mut c_void,
    window: WindowId,
    choices: *const sys::LbExtensionSidebarChoice,
    choice_count: usize,
) {
    // SAFETY: The engine calls back with its context and `choice_count` choices, whose strings are valid for the call.
    let (shared, choices) = unsafe { (shared(context), slice_or_empty(choices, choice_count)) };
    let sidebars = choices
        .iter()
        .map(|choice| ExtensionSidebarChoice {
            // SAFETY: As above.
            id: unsafe { lb_string(choice.id) }.unwrap_or_default(),
            // SAFETY: As above.
            name: unsafe { lb_string(choice.name) }.unwrap_or_default(),
        })
        .collect();
    shared.send(EngineEvent::ExtensionSidebars { window, sidebars });
}

unsafe extern "C" fn on_pointer_lock_changed(
    context: *mut c_void,
    tab: TabId,
    locked: bool,
    host: sys::LbString,
) {
    // SAFETY: The engine calls back with its context. The host is valid for the call.
    let (shared, host) = unsafe { (shared(context), lb_string(host)) };
    shared.send(EngineEvent::PointerLock {
        tab,
        locked,
        host: host.filter(|host| !host.is_empty()),
    });
}

unsafe extern "C" fn on_dictionary_lookup(
    context: *mut c_void,
    tab: TabId,
    lookup: *const sys::LbDictionaryLookup,
) {
    // SAFETY: The engine calls back with its context and a lookup. Its strings are valid for the call.
    let (shared, lookup) = unsafe { (shared(context), &*lookup) };
    // SAFETY: As above.
    let Some(text) = (unsafe { lb_string(lookup.text) }) else {
        return;
    };
    let font = lookup.has_style.then(|| LookUpFont {
        // SAFETY: As above.
        family: unsafe { lb_string(lookup.font_family) }.unwrap_or_default(),
        weight: lookup.weight,
        italic: lookup.italic,
        point_size: lookup.point_size,
        optical_size: (lookup.optical_size > 0.).then_some(lookup.optical_size),
    });
    shared.send(EngineEvent::DictionaryLookup(
        tab,
        DictionaryLookup {
            text,
            font,
            position: (lookup.x as f32, lookup.y as f32),
        },
    ));
}

unsafe extern "C" fn on_authentication(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    origin: sys::LbString,
    other_site: bool,
    not_private: bool,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, origin) = unsafe { (shared(context), lb_string(origin)) };
    shared.send(EngineEvent::Authentication(
        tab,
        AuthenticationRequest {
            request,
            origin: origin.unwrap_or_default(),
            other_site,
            not_private,
        },
    ));
}

unsafe extern "C" fn on_authentication_cancelled(context: *mut c_void, tab: TabId, request: u64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::AuthenticationCancelled { tab, request });
}

unsafe extern "C" fn on_activate_tab(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ActivateTab(tab));
}

unsafe extern "C" fn on_new_tab_page_changed(context: *mut c_void, url: sys::LbString) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, url) = unsafe { (shared(context), lb_string(url)) };
    shared.send(EngineEvent::NewTabPage(url.unwrap_or_default()));
}

unsafe extern "C" fn on_session_history(
    context: *mut c_void,
    tab: TabId,
    back: bool,
    entries: *const sys::LbSessionHistoryEntry,
    entry_count: usize,
) {
    // SAFETY: The engine calls back with its context and `entry_count` entries that are valid for the call.
    let (shared, entries) = unsafe {
        (
            shared(context),
            if entries.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(entries, entry_count)
            },
        )
    };
    let entries = entries
        .iter()
        .map(|entry| SessionHistoryEntry {
            step: entry.step,
            // SAFETY: The strings of the entry are valid for the call.
            url: unsafe { lb_string(entry.url) }.unwrap_or_default(),
            title: unsafe { lb_string(entry.title) }.filter(|title| !title.is_empty()),
        })
        .collect();
    shared.send(EngineEvent::SessionHistory { tab, back, entries });
}

unsafe extern "C" fn on_picture_in_picture(
    context: *mut c_void,
    update: *const sys::LbPictureInPicture,
) {
    // SAFETY: The engine calls back with its context and an update that is valid for the call.
    let (shared, update) = unsafe { (shared(context), &*update) };
    let layer = NonZeroU32::new(update.context_id);
    let size = PictureInPictureSize {
        size: gpui::size(update.width as f32, update.height as f32),
        minimum: gpui::size(update.minimum_width as f32, update.minimum_height as f32),
        maximum: gpui::size(update.maximum_width as f32, update.maximum_height as f32),
    };
    let event = match update.event {
        sys::LB_PICTURE_IN_PICTURE_OPEN => PictureInPictureEvent::Open { size, layer },
        sys::LB_PICTURE_IN_PICTURE_RESIZE => PictureInPictureEvent::Resize(size),
        sys::LB_PICTURE_IN_PICTURE_REMOTE_LAYER => PictureInPictureEvent::LayerChanged(layer),
        sys::LB_PICTURE_IN_PICTURE_BACK_TO_TAB => PictureInPictureEvent::BackToTab,
        sys::LB_PICTURE_IN_PICTURE_PRESS_HANDLED => PictureInPictureEvent::PressHandled {
            page_claimed_press: update.page_claimed_press,
        },
        _ => PictureInPictureEvent::Close,
    };
    shared.send(EngineEvent::PictureInPicture(PictureInPictureChange {
        tab: update.tab,
        owner_tab: update.owner_tab,
        event,
    }));
}

unsafe extern "C" fn on_page_background_changed(context: *mut c_void, tab: TabId, color: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PageBackgroundChanged(
        tab,
        gpui::rgba(color).into(),
    ));
}

unsafe extern "C" fn on_window_request(context: *mut c_void, request: *const sys::LbWindowRequest) {
    // SAFETY: The engine calls back with its context and a request whose moves and URLs are valid for the call.
    let (shared, request) = unsafe { (shared(context), &*request) };
    // SAFETY: As above.
    let moves = unsafe { slice_or_empty(request.moves, request.move_count) };
    // SAFETY: As above.
    let urls = unsafe { slice_or_empty(request.urls, request.url_count) }
        .iter()
        // SAFETY: As above.
        .filter_map(|url| unsafe { lb_string(*url) })
        .collect();
    let change = WindowChange {
        focused: request.has_focused.then_some(request.focused),
        state: request.has_state.then_some(match request.state {
            sys::LB_WINDOW_STATE_MINIMIZED => RequestedWindowState::Minimized,
            sys::LB_WINDOW_STATE_MAXIMIZED => RequestedWindowState::Maximized,
            sys::LB_WINDOW_STATE_FULLSCREEN => RequestedWindowState::Fullscreen,
            _ => RequestedWindowState::Normal,
        }),
        left: request.has_left.then_some(request.left),
        top: request.has_top.then_some(request.top),
        width: request.has_width.then_some(request.width),
        height: request.has_height.then_some(request.height),
    };
    let kind = match request.kind {
        sys::LB_WINDOW_REQUEST_MOVE_TABS => WindowRequestKind::MoveTabs(
            moves
                .iter()
                .map(|tab_move| TabMove {
                    tab: tab_move.tab,
                    window: tab_move.window,
                    index: tab_move.index as usize,
                })
                .collect(),
        ),
        sys::LB_WINDOW_REQUEST_ACTIVATE_TAB => WindowRequestKind::ActivateTab(request.tab),
        sys::LB_WINDOW_REQUEST_SET_TAB_PINNED => WindowRequestKind::SetTabPinned {
            tab: request.tab,
            pinned: request.pinned,
        },
        sys::LB_WINDOW_REQUEST_OPEN_WINDOW => WindowRequestKind::OpenWindow {
            tab: (request.tab != 0).then_some(request.tab),
            urls,
            change,
            private: request.is_private,
        },
        sys::LB_WINDOW_REQUEST_CHANGE_WINDOW => WindowRequestKind::ChangeWindow {
            window: request.window,
            change,
            draw_attention: request.draw_attention,
        },
        sys::LB_WINDOW_REQUEST_REMOVE_WINDOW => WindowRequestKind::RemoveWindow(request.window),
        kind => {
            let error = format!("The browser cannot do request {kind}");
            // SAFETY: The error is valid for the call. The call copies it.
            unsafe {
                sys::lb_window_request_done(request.id, error.as_ptr().cast(), error.len(), 0)
            };
            return;
        }
    };
    shared.send(EngineEvent::WindowRequest(WindowRequest {
        id: request.id,
        kind,
    }));
}

/// # Safety
///
/// When `items` is not null, it points to `count` valid items.
unsafe fn slice_or_empty<'a, T>(items: *const T, count: usize) -> &'a [T] {
    if items.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: The caller passes valid items.
        unsafe { slice::from_raw_parts(items, count) }
    }
}

unsafe extern "C" fn on_extension_actions_changed(
    context: *mut c_void,
    window: WindowId,
    actions: *const sys::LbExtensionAction,
    action_count: usize,
    has_extensions: bool,
) {
    // SAFETY: The engine calls back with its context and `action_count` actions. Their strings and icons are valid for
    // the call.
    let (shared, actions) = unsafe {
        (
            shared(context),
            if actions.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(actions, action_count)
            },
        )
    };
    let color = |rgba: u32| (rgba != 0).then(|| gpui::Hsla::from(gpui::rgba(rgba)));
    let actions = actions
        .iter()
        .map(|action| {
            // SAFETY: As above.
            let text = |string| unsafe { lb_string(string) }.unwrap_or_default();
            let icon =
                (!action.icon_bgra.is_null() && action.icon_width != 0 && action.icon_height != 0)
                    .then(|| {
                        Frame {
                            width: action.icon_width,
                            height: action.icon_height,
                            device_pixel_ratio: 1.,
                            // SAFETY: As above.
                            bgra: unsafe {
                                copy_pixels(
                                    action.icon_width,
                                    action.icon_height,
                                    action.icon_stride,
                                    action.icon_bgra,
                                    false,
                                )
                            },
                        }
                    });
            ExtensionAction {
                id: text(action.id),
                name: text(action.name),
                title: text(action.title),
                badge_text: text(action.badge_text),
                badge_background_color: color(action.badge_background_color),
                badge_text_color: color(action.badge_text_color),
                enabled: action.enabled,
                pinned: action.pinned,
                has_options_page: action.has_options_page,
                icon,
            }
        })
        .collect();
    shared.send(EngineEvent::ExtensionActions {
        window: (window != 0).then_some(window),
        actions,
        has_extensions,
    });
}

unsafe extern "C" fn on_extension_popup(
    context: *mut c_void,
    event: u32,
    popup_tab: TabId,
    owner_tab: TabId,
    extension_id: sys::LbString,
    width: u32,
    height: u32,
) {
    // SAFETY: The engine calls back with its context and the ID, which is valid for the call.
    let (shared, extension_id) = unsafe { (shared(context), lb_string(extension_id)) };
    shared.send(EngineEvent::ExtensionPopup(ExtensionPopupChange {
        event: match event {
            sys::LB_EXTENSION_POPUP_OPEN => ExtensionPopupEvent::Open,
            sys::LB_EXTENSION_POPUP_RESIZE => ExtensionPopupEvent::Resize,
            _ => ExtensionPopupEvent::Close,
        },
        popup_tab,
        owner_tab,
        extension_id: extension_id.unwrap_or_default(),
        width,
        height,
    }));
}

unsafe extern "C" fn on_tab_preview(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let preview = (width != 0 && height != 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.,
        // SAFETY: The engine passes `height` rows of pixels, `stride` bytes apart. They are valid for the call.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, true) },
    });
    shared.send(EngineEvent::TabPreview(tab, preview));
}

unsafe extern "C" fn on_screenshot(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let image = (width != 0 && height != 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.,
        // SAFETY: The engine passes `height` rows of pixels, `stride` bytes apart. They are valid for the call. The
        // frames of a page are opaque, whatever their format says. The page paints its canvas color under them.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, true) },
    });
    shared.send(EngineEvent::Screenshot {
        tab,
        request,
        image,
    });
}

unsafe extern "C" fn on_download_changed(context: *mut c_void, download: *const sys::LbDownload) {
    // SAFETY: The engine calls back with its context and a download. Its strings are valid for the call.
    let (shared, download) = unsafe { (shared(context), &*download) };
    // SAFETY: As above.
    let text = |string| unsafe { lb_string(string) };
    let download = Download {
        id: download.id,
        url: text(download.url).unwrap_or_default(),
        path: text(download.path).unwrap_or_default().into(),
        status: match download.status {
            sys::LB_DOWNLOAD_PAUSED => DownloadStatus::Paused,
            sys::LB_DOWNLOAD_COMPLETED => DownloadStatus::Completed,
            sys::LB_DOWNLOAD_CANCELED => DownloadStatus::Canceled,
            sys::LB_DOWNLOAD_FAILED => DownloadStatus::Failed,
            _ => DownloadStatus::InProgress,
        },
        downloaded_size: download.downloaded_size,
        total_size: u64::try_from(download.total_size).ok(),
        bytes_per_second: u64::try_from(download.bytes_per_second).ok(),
        error: text(download.error),
        can_resume: download.can_resume,
        can_retry: download.can_retry,
        is_waiting_to_retry: download.is_waiting_to_retry,
        created_time: download.created_time,
    };
    shared.send(EngineEvent::DownloadChanged(download));
}

unsafe extern "C" fn on_permission_prompt(
    context: *mut c_void,
    tab: TabId,
    prompt: *const sys::LbPermissionPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt. Its strings and devices are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let devices = if prompt.devices.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `device_count` devices.
        unsafe { slice::from_raw_parts(prompt.devices, prompt.device_count) }
    };
    let permission = match prompt.permission {
        sys::LB_PERMISSION_CAMERA => Permission::Camera,
        sys::LB_PERMISSION_MICROPHONE => Permission::Microphone,
        sys::LB_PERMISSION_NOTIFICATIONS => Permission::Notifications,
        _ => Permission::Geolocation,
    };
    shared.send(EngineEvent::PermissionPrompt(
        tab,
        PermissionPrompt {
            request: prompt.request_id,
            permission,
            // SAFETY: The strings are valid for the call.
            requester: unsafe { lb_string(prompt.requester) }.unwrap_or_default(),
            system_denied_notice: prompt.system_denied_notice,
            show_os_hint: prompt.show_os_hint,
            devices: devices
                .iter()
                .map(|device| PermissionDevice {
                    // SAFETY: The strings are valid for the call.
                    id: unsafe { lb_string(device.id) }.unwrap_or_default(),
                    // SAFETY: The strings are valid for the call.
                    label: unsafe { lb_string(device.label) }.unwrap_or_default(),
                    is_default: device.is_default,
                })
                .collect(),
        },
    ));
}

unsafe extern "C" fn on_input_method_state(
    context: *mut c_void,
    tab: TabId,
    state: *const sys::LbInputMethodState,
) {
    // SAFETY: The engine calls back with its context and a state that is valid for the call.
    let (shared, state) = unsafe { (shared(context), &*state) };
    shared.send(EngineEvent::InputMethodState(
        tab,
        InputMethodState {
            enabled: state.enabled,
            sensitive: state.sensitive,
            caret: state.has_caret.then_some([
                state.caret_x,
                state.caret_y,
                state.caret_width,
                state.caret_height,
            ]),
        },
    ));
}

unsafe extern "C" fn on_permission_prompt_cancelled(
    context: *mut c_void,
    tab: TabId,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PermissionPromptCancelled { tab, request });
}

unsafe extern "C" fn on_download_removed(context: *mut c_void, id: u64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::DownloadRemoved(id));
}

unsafe extern "C" fn on_find_result(
    context: *mut c_void,
    tab: TabId,
    current_match: u64,
    match_count: i64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::FindResult {
        tab,
        current_match: current_match as usize,
        match_count: usize::try_from(match_count).ok(),
    });
}

unsafe extern "C" fn on_script_result(
    context: *mut c_void,
    tab: TabId,
    request_id: u64,
    text: *const c_char,
    text_length: usize,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call. The string can be null.
    let (shared, text) = unsafe { (shared(context), string(text, text_length)) };
    shared.send(EngineEvent::ScriptResult {
        tab,
        request_id,
        text,
    });
}

unsafe extern "C" fn on_swipe_available(
    context: *mut c_void,
    tab: TabId,
    gesture: u64,
    back: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::SwipeAvailable { tab, gesture, back });
}

unsafe extern "C" fn on_tab_settings_changed(
    context: *mut c_void,
    settings: *const sys::LbTabSettings,
) {
    // SAFETY: The engine calls back with its context and settings that are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    shared.send(EngineEvent::TabSettings(TabSettings::from_sys(settings)));
}

unsafe extern "C" fn on_choose_extension_file(context: *mut c_void) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ChooseExtensionFile);
}

unsafe extern "C" fn on_extension_prompt(
    context: *mut c_void,
    prompt: *const sys::LbExtensionPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt. Its strings and lines are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let lines = if prompt.lines.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `line_count` lines.
        unsafe { slice::from_raw_parts(prompt.lines, prompt.line_count) }
    };
    // SAFETY: Every string of the prompt is valid for the call.
    let string = |string| unsafe { lb_string(string) }.filter(|string| !string.is_empty());
    shared.send(EngineEvent::ExtensionPrompt(ExtensionPrompt {
        kind: if prompt.kind == sys::LB_EXTENSION_PROMPT_PERMISSIONS {
            ExtensionPromptKind::Permissions
        } else {
            ExtensionPromptKind::Install
        },
        request: prompt.request_id,
        title: string(prompt.title).unwrap_or_default(),
        subtitle: string(prompt.subtitle),
        intro: string(prompt.intro).unwrap_or_default(),
        lines: lines
            .iter()
            .map(|line| (line.is_heading, string(line.text).unwrap_or_default()))
            .collect(),
        notice: string(prompt.notice),
        accept_label: string(prompt.accept_label).unwrap_or_else(|| "OK".into()),
    }));
}

unsafe extern "C" fn on_notice(context: *mut c_void, title: sys::LbString, text: sys::LbString) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, title, text) = unsafe { (shared(context), lb_string(title), lb_string(text)) };
    shared.send(EngineEvent::Notice {
        title: title.unwrap_or_default(),
        text: text.unwrap_or_default(),
    });
}

unsafe extern "C" fn on_top_sites(
    context: *mut c_void,
    _request_id: u64,
    pages: *const sys::LbPage,
    page_count: usize,
) {
    // SAFETY: The engine calls back with its context and `page_count` pages that are valid for the call.
    let (shared, pages) = unsafe {
        (
            shared(context),
            if pages.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(pages, page_count)
            },
        )
    };
    let pages = pages
        .iter()
        .map(|page| HistoryPage {
            // SAFETY: The strings and the favicon of the page are valid for the call.
            url: unsafe { lb_string(page.url) }.unwrap_or_default(),
            title: unsafe { lb_string(page.title) }.unwrap_or_default(),
            favicon_png: (!page.favicon_png.is_null() && page.favicon_png_length > 0).then(|| {
                // SAFETY: The favicon is `favicon_png_length` bytes.
                unsafe { slice::from_raw_parts(page.favicon_png, page.favicon_png_length) }.to_vec()
            }),
        })
        .collect();
    shared.send(EngineEvent::TopSites(pages));
}

unsafe extern "C" fn on_suggestions(
    context: *mut c_void,
    query: u64,
    suggestions: *const sys::LbSuggestion,
    suggestion_count: usize,
    _is_final: bool,
) {
    // SAFETY: The engine calls back with its context and `suggestion_count` suggestions that are valid for the call.
    let (shared, suggestions) = unsafe {
        (
            shared(context),
            if suggestions.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(suggestions, suggestion_count)
            },
        )
    };
    let suggestions = suggestions
        .iter()
        .map(|suggestion| {
            // SAFETY: The strings of the suggestion are valid for the call.
            let string = |string| unsafe { lb_string(string) }.filter(|string| !string.is_empty());
            Suggestion {
                kind: match suggestion.kind {
                    sys::LB_SUGGESTION_BROWSER_PAGE => SuggestionKind::BrowserPage,
                    sys::LB_SUGGESTION_HISTORY => SuggestionKind::History,
                    sys::LB_SUGGESTION_BOOKMARK => SuggestionKind::Bookmark,
                    sys::LB_SUGGESTION_SEARCH => SuggestionKind::Search,
                    sys::LB_SUGGESTION_CHOOSE_SEARCH_ENGINE => SuggestionKind::ChooseSearchEngine,
                    _ => SuggestionKind::Url,
                },
                text: string(suggestion.text).unwrap_or_default(),
                display_text: string(suggestion.display_text).unwrap_or_default(),
                title: string(suggestion.title),
                subtitle: string(suggestion.subtitle),
                can_be_inline_completed: suggestion.can_be_inline_completed,
                favicon: (!suggestion.favicon_png.is_null() && suggestion.favicon_png_length > 0)
                    .then(|| {
                        // SAFETY: The favicon is `favicon_png_length` bytes, valid for the call.
                        let png = unsafe {
                            slice::from_raw_parts(
                                suggestion.favicon_png,
                                suggestion.favicon_png_length,
                            )
                        };
                        Arc::new(gpui::Image::from_bytes(
                            gpui::ImageFormat::PNG,
                            crate::favicon::shrink_favicon_png(
                                png.to_vec(),
                                crate::favicon::SMALL_FAVICON,
                            ),
                        ))
                    }),
            }
        })
        .collect();
    shared.send(EngineEvent::Suggestions { query, suggestions });
}

unsafe extern "C" fn on_dialog(
    context: *mut c_void,
    tab: TabId,
    kind: u32,
    message: sys::LbString,
    default_text: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, message, default_text) =
        unsafe { (shared(context), lb_string(message), lb_string(default_text)) };
    let kind = match kind {
        sys::LB_DIALOG_CONFIRM => DialogKind::Confirm,
        sys::LB_DIALOG_PROMPT => DialogKind::Prompt,
        sys::LB_DIALOG_BEFORE_UNLOAD => DialogKind::BeforeUnload,
        _ => DialogKind::Alert,
    };
    shared.send(EngineEvent::Dialog(
        tab,
        Dialog {
            kind,
            message: message.unwrap_or_default(),
            default_text: default_text.unwrap_or_default(),
        },
    ));
}

unsafe extern "C" fn on_file_picker(
    context: *mut c_void,
    tab: TabId,
    allow_multiple: bool,
    accept: *const sys::LbString,
    accept_count: usize,
) {
    // SAFETY: The engine calls back with its context and `accept_count` strings that are valid for the call.
    let (shared, accept) = unsafe {
        (
            shared(context),
            if accept.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(accept, accept_count)
            },
        )
    };
    let accept = accept
        .iter()
        // SAFETY: Each string is valid for the call.
        .filter_map(|string| unsafe { lb_string(*string) })
        .collect();
    shared.send(EngineEvent::FilePicker {
        tab,
        allow_multiple,
        accept,
    });
}

unsafe extern "C" fn on_date_picker(
    context: *mut c_void,
    tab: TabId,
    input_type: sys::LbString,
    value: sys::LbString,
    minimum: sys::LbString,
    maximum: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, request) = unsafe {
        (
            shared(context),
            DatePickerRequest {
                input_type: lb_string(input_type).unwrap_or_default(),
                value: lb_string(value).unwrap_or_default(),
                minimum: lb_string(minimum).unwrap_or_default(),
                maximum: lb_string(maximum).unwrap_or_default(),
            },
        )
    };
    shared.send(EngineEvent::DatePicker(tab, request));
}

unsafe extern "C" fn on_color_picker(context: *mut c_void, tab: TabId, color: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ColorPicker(tab, gpui::rgba(color)));
}

/// # Safety
///
/// `context` must be the pointer to [`Shared`] that [`Engine::start`] passed to the engine.
unsafe fn shared<'a>(context: *mut c_void) -> &'a Shared {
    // SAFETY: The caller passes the context that the engine started with. The context outlives the engine.
    unsafe { &*(context as *const Shared) }
}

/// # Safety
///
/// `characters` must point to `length` bytes, or be null.
unsafe fn string(characters: *const c_char, length: usize) -> Option<String> {
    if characters.is_null() {
        return None;
    }
    // SAFETY: The caller passes `length` valid bytes.
    let bytes = unsafe { slice::from_raw_parts(characters.cast::<u8>(), length) };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// # Safety
///
/// `bgra` must point to `height` rows of at least `width * 4` bytes, `stride` bytes apart.
unsafe fn copy_pixels(
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
) -> Vec<u8> {
    let row_length = width as usize * 4;
    let height = height as usize;
    let mut pixels = Vec::with_capacity(row_length * height);
    if stride == row_length {
        // SAFETY: The rows are contiguous, so the whole image is `row_length * height` bytes.
        pixels.extend_from_slice(unsafe { slice::from_raw_parts(bgra, row_length * height) });
    } else {
        for row in 0..height {
            // SAFETY: Each row starts `stride` bytes after the row before it. Each row holds `row_length` bytes.
            pixels.extend_from_slice(unsafe {
                slice::from_raw_parts(bgra.add(row * stride), row_length)
            });
        }
    }
    if opaque {
        // SAFETY: Any four bytes are a valid u32.
        let (head, words, tail) = unsafe { pixels.align_to_mut::<u32>() };
        debug_assert!(
            head.is_empty() && tail.is_empty(),
            "a Vec<u8> of pixels is aligned for u32"
        );
        for word in words {
            *word |= u32::from_le_bytes([0, 0, 0, 0xff]);
        }
    }
    pixels
}

unsafe extern "C" fn on_ready(
    context: *mut c_void,
    ok: bool,
    error: *const c_char,
    error_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, error) = unsafe { (shared(context), string(error, error_length)) };
    let result = if ok {
        Ok(())
    } else {
        Err(error.unwrap_or_else(|| "unknown error".into()))
    };
    shared.send(EngineEvent::Ready(result));
}

unsafe extern "C" fn on_tab_opened(
    context: *mut c_void,
    tab: TabId,
    opener: TabId,
    window: WindowId,
    activate: bool,
    is_private: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabOpened {
        tab,
        opener: (opener != 0).then_some(opener),
        window: (window != 0).then_some(window),
        activate,
        is_private,
    });
}

unsafe extern "C" fn on_zoom_changed(context: *mut c_void, tab: TabId, zoom_level: f64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ZoomChanged(tab, zoom_level));
}

unsafe extern "C" fn on_validation_message(
    context: *mut c_void,
    tab: TabId,
    x: i32,
    y: i32,
    message: *const c_char,
    message_length: usize,
) {
    // SAFETY: The engine calls back with its context and a message that is valid for the call.
    let (shared, message) = unsafe { (shared(context), string(message, message_length)) };
    shared.send(EngineEvent::ValidationMessage {
        tab,
        position: (x as f32, y as f32),
        message: message.unwrap_or_default(),
    });
}

unsafe extern "C" fn on_tooltip_changed(
    context: *mut c_void,
    tab: TabId,
    x: i32,
    y: i32,
    text: *const c_char,
    text_length: usize,
) {
    // SAFETY: The engine calls back with its context and a text that is valid for the call. The text can be null.
    let (shared, text) = unsafe { (shared(context), string(text, text_length)) };
    shared.send(EngineEvent::TooltipChanged {
        tab,
        position: (x as f32, y as f32),
        text: text.filter(|text| !text.trim().is_empty()),
    });
}

unsafe extern "C" fn on_tab_indicators_changed(
    context: *mut c_void,
    tab: TabId,
    indicators: u32,
    muted: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabIndicators {
        tab,
        indicators: TabIndicators {
            playing_audio: indicators & sys::LB_TAB_INDICATOR_PLAYING_AUDIO != 0,
            using_location: indicators & sys::LB_TAB_INDICATOR_USING_LOCATION != 0,
            using_microphone: indicators & sys::LB_TAB_INDICATOR_USING_MICROPHONE != 0,
            using_camera: indicators & sys::LB_TAB_INDICATOR_USING_CAMERA != 0,
            sharing_display: indicators & sys::LB_TAB_INDICATOR_SHARING_DISPLAY != 0,
        },
        muted,
    });
}

unsafe extern "C" fn on_external_url_confirmation(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    url: sys::LbString,
    initiator: sys::LbString,
    application: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let shared = unsafe { shared(context) };
    // SAFETY: As above.
    let text = |string| unsafe { lb_string(string) }.filter(|text| !text.is_empty());
    shared.send(EngineEvent::ExternalUrlConfirmation(
        tab,
        ExternalUrlRequest {
            request,
            url: text(url).unwrap_or_default(),
            initiator: text(initiator),
            application: text(application),
        },
    ));
}

unsafe extern "C" fn on_paste_confirmation(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    x: i32,
    y: i32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasteConfirmation {
        tab,
        request,
        position: (x as f32, y as f32),
    });
}

unsafe extern "C" fn on_paste_confirmation_cancelled(
    context: *mut c_void,
    tab: TabId,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasteConfirmationCancelled { tab, request });
}

unsafe extern "C" fn on_passkey_prompt(
    context: *mut c_void,
    tab: TabId,
    prompt: *const sys::LbPasskeyPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt. Its strings and QR code are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let options = if prompt.options.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `option_count` options.
        unsafe { slice::from_raw_parts(prompt.options, prompt.option_count) }
    };
    let qr_code = if prompt.qr_code.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `qr_code_length` bytes of QR code.
        unsafe { slice::from_raw_parts(prompt.qr_code, prompt.qr_code_length) }
    };
    let step = match prompt.step {
        sys::LB_PASSKEY_STEP_CHOICE => PasskeyStep::Choice {
            kind: match prompt.kind {
                sys::LB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY => {
                    PasskeyChoiceKind::AccountOrSecurityKey
                }
                sys::LB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL => {
                    PasskeyChoiceKind::AccountForFormControl
                }
                sys::LB_PASSKEY_CHOICE_AUTHENTICATOR => PasskeyChoiceKind::Authenticator,
                sys::LB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN => {
                    PasskeyChoiceKind::OtherWaysToSignIn
                }
                sys::LB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE => PasskeyChoiceKind::OtherWaysToCreate,
                sys::LB_PASSKEY_CHOICE_PASSKEYS_NOT_READ => PasskeyChoiceKind::PasskeysNotRead,
                _ => PasskeyChoiceKind::Account,
            },
            options: options
                .iter()
                // SAFETY: The strings are valid for the call.
                .map(|option| unsafe { lb_string(*option) }.unwrap_or_default())
                .collect(),
        },
        sys::LB_PASSKEY_STEP_SECURITY_KEY => PasskeyStep::SecurityKey {
            creating: prompt.kind == sys::LB_SECURITY_KEY_CREATE_PASSKEY,
            qr_code: QrCode::from_modules(qr_code),
        },
        sys::LB_PASSKEY_STEP_PIN => PasskeyStep::Pin(match prompt.kind {
            sys::LB_PIN_SECURITY_KEY_WRONG => PinReason::SecurityKeyWrong,
            sys::LB_PIN_NEW_BROWSER_PIN => PinReason::NewBrowserPin,
            sys::LB_PIN_BROWSER_PIN_REQUIRED => PinReason::BrowserPinRequired,
            sys::LB_PIN_BROWSER_PIN_WRONG => PinReason::BrowserPinWrong,
            _ => PinReason::SecurityKeyRequired,
        }),
        _ => PasskeyStep::Message(match prompt.kind {
            sys::LB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY => {
                PasskeyMessage::SecurityKeyAlreadyHasPasskey
            }
            sys::LB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED => {
                PasskeyMessage::SecurityKeyPinBlocked
            }
            sys::LB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED => {
                PasskeyMessage::SecurityKeyNotSupported
            }
            sys::LB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY => PasskeyMessage::PhoneHasNoPasskey,
            sys::LB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY => {
                PasskeyMessage::PhoneAlreadyHasPasskey
            }
            sys::LB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED => PasskeyMessage::PhoneNotSupported,
            _ => PasskeyMessage::SecurityKeyHasNoPasskey,
        }),
    };
    shared.send(EngineEvent::PasskeyPrompt(
        tab,
        PasskeyPrompt {
            request: prompt.request_id,
            // SAFETY: The strings are valid for the call.
            site: unsafe { lb_string(prompt.site) }.unwrap_or_default(),
            step,
        },
    ));
}

unsafe extern "C" fn on_passkey_phone_state(context: *mut c_void, tab: TabId, state: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let state = match state {
        sys::LB_PHONE_BLUETOOTH_IS_OFF => PhoneState::BluetoothIsOff,
        sys::LB_PHONE_BLUETOOTH_IS_NOT_ALLOWED => PhoneState::BluetoothIsNotAllowed,
        sys::LB_PHONE_NO_BLUETOOTH => PhoneState::NoBluetooth,
        sys::LB_PHONE_CONNECTING => PhoneState::Connecting,
        sys::LB_PHONE_WAITING_FOR_USER => PhoneState::WaitingForUser,
        _ => PhoneState::ShowsQrCode,
    };
    shared.send(EngineEvent::PasskeyPhoneState(tab, state));
}

unsafe extern "C" fn on_passkey_prompt_dismissed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasskeyPromptDismissed(tab));
}

unsafe extern "C" fn on_site_settings(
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

unsafe extern "C" fn on_devtools_changed(context: *mut c_void, enabled: bool, port: u16) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::DevToolsChanged(enabled.then_some(port)));
}

unsafe extern "C" fn on_tab_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.frames.lock().remove(&tab);
    shared.send(EngineEvent::TabClosed(tab));
}

unsafe extern "C" fn on_read_clipboard(context: *mut c_void, request: u64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ReadClipboard(request));
}

unsafe extern "C" fn on_write_clipboard(
    context: *mut c_void,
    data: *const u8,
    length: usize,
    is_png: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let data = if data.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `length` bytes at `data`, valid for the call.
        unsafe { slice::from_raw_parts(data, length) }
    };
    shared.send(EngineEvent::WriteClipboard(if is_png {
        ClipboardContent::Png(data.to_vec())
    } else {
        ClipboardContent::Text(String::from_utf8_lossy(data).into_owned())
    }));
}

unsafe extern "C" fn on_open_downloaded_file(
    context: *mut c_void,
    path: sys::LbString,
    reveal: bool,
) {
    // SAFETY: The engine calls back with its context, and the path is valid for the call.
    let (shared, path) = unsafe { (shared(context), lb_string(path)) };
    if let Some(path) = path {
        shared.send(EngineEvent::OpenDownloadedFile {
            path: path.into(),
            reveal,
        });
    }
}

unsafe extern "C" fn on_show_tab(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ShowTab(tab));
}

unsafe extern "C" fn on_display_sharing_changed(
    context: *mut c_void,
    tab: TabId,
    displays: *const sys::LbSharedDisplay,
    display_count: usize,
) {
    // SAFETY: The engine calls back with its context and `display_count` displays that are valid for the call.
    let (shared, displays) = unsafe {
        (
            shared(context),
            if displays.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(displays, display_count)
            },
        )
    };
    let displays = displays
        .iter()
        .map(|display| SharedDisplay {
            kind: if display.kind == sys::LB_SHARED_DISPLAY_WINDOW {
                SharedDisplayKind::Window
            } else {
                SharedDisplayKind::Screen
            },
            // SAFETY: The label is valid for the call.
            label: unsafe { lb_string(display.label) }.unwrap_or_default(),
        })
        .collect();
    shared.send(EngineEvent::DisplaySharing { tab, displays });
}

unsafe extern "C" fn on_tab_discarded(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.frames.lock().remove(&tab);
    shared.send(EngineEvent::TabDiscarded(tab));
}

unsafe extern "C" fn on_title_changed(
    context: *mut c_void,
    tab: TabId,
    title: *const c_char,
    title_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, title) = unsafe { (shared(context), string(title, title_length)) };
    shared.send(EngineEvent::TitleChanged(tab, title.unwrap_or_default()));
}

unsafe extern "C" fn on_url_changed(
    context: *mut c_void,
    tab: TabId,
    url: sys::LbString,
    address_text: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, url, address_text) =
        unsafe { (shared(context), lb_string(url), lb_string(address_text)) };
    shared.send(EngineEvent::UrlChanged {
        tab,
        url: url.unwrap_or_default(),
        address_text: address_text.unwrap_or_default(),
    });
}

unsafe extern "C" fn on_loading_changed(context: *mut c_void, tab: TabId, is_loading: bool) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::LoadingChanged(tab, is_loading));
}

unsafe extern "C" fn on_navigation_changed(
    context: *mut c_void,
    tab: TabId,
    can_go_back: bool,
    can_go_forward: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::NavigationChanged {
        tab,
        can_go_back,
        can_go_forward,
    });
}

#[allow(clippy::too_many_arguments, reason = "the signature of the C callback")]
unsafe extern "C" fn on_frame(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
    device_pixel_ratio: f64,
) {
    if width == 0 || height == 0 || bgra.is_null() {
        return;
    }
    // SAFETY: The engine calls back with its context and a frame of `height` rows, `stride` bytes apart.
    let (shared, bgra) = unsafe {
        (
            shared(context),
            copy_pixels(width, height, stride, bgra, opaque),
        )
    };
    let frame = Frame {
        width,
        height,
        device_pixel_ratio: device_pixel_ratio as f32,
        bgra,
    };
    // Send `FrameReady` only for an empty slot. For a full slot, the engine already sent it, and the shell did not take
    // the frame yet.
    if shared.frames.lock().insert(tab, frame).is_none() {
        shared.send(EngineEvent::FrameReady(tab));
    }
}

unsafe extern "C" fn on_favicon_changed(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let favicon = (width > 0 && height > 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.0,
        // SAFETY: The engine passes an image of `height` rows, `stride` bytes apart.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, false) },
    });
    shared.send(EngineEvent::FaviconChanged(tab, favicon));
}

unsafe extern "C" fn on_cursor_changed(context: *mut c_void, tab: TabId, cursor: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let style = match cursor {
        sys::LB_CURSOR_HIDDEN => {
            shared.send(EngineEvent::CursorChanged(tab, PageCursor::Hidden));
            return;
        }
        sys::LB_CURSOR_HAND => CursorStyle::PointingHand,
        sys::LB_CURSOR_IBEAM => CursorStyle::IBeam,
        sys::LB_CURSOR_VERTICAL_IBEAM => CursorStyle::IBeamCursorForVerticalLayout,
        sys::LB_CURSOR_CROSSHAIR => CursorStyle::Crosshair,
        sys::LB_CURSOR_RESIZE_HORIZONTAL => CursorStyle::ResizeLeftRight,
        sys::LB_CURSOR_RESIZE_VERTICAL => CursorStyle::ResizeUpDown,
        sys::LB_CURSOR_RESIZE_DIAGONAL_TLBR => CursorStyle::ResizeUpLeftDownRight,
        sys::LB_CURSOR_RESIZE_DIAGONAL_BLTR => CursorStyle::ResizeUpRightDownLeft,
        sys::LB_CURSOR_RESIZE_COLUMN => CursorStyle::ResizeColumn,
        sys::LB_CURSOR_RESIZE_ROW => CursorStyle::ResizeRow,
        sys::LB_CURSOR_OPEN_HAND => CursorStyle::OpenHand,
        sys::LB_CURSOR_CLOSED_HAND => CursorStyle::ClosedHand,
        sys::LB_CURSOR_NOT_ALLOWED => CursorStyle::OperationNotAllowed,
        sys::LB_CURSOR_DRAG_COPY => CursorStyle::DragCopy,
        sys::LB_CURSOR_DRAG_LINK => CursorStyle::DragLink,
        _ => CursorStyle::Arrow,
    };
    shared.send(EngineEvent::CursorChanged(tab, PageCursor::Standard(style)));
}

unsafe extern "C" fn on_image_cursor_changed(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    bgra: *const u8,
    hotspot_x: i32,
    hotspot_y: i32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    if width == 0 || height == 0 || bgra.is_null() {
        return;
    }
    let image = CursorImage {
        width,
        height,
        // SAFETY: The engine passes an image of `height` rows of `width * 4` bytes.
        bgra: unsafe { copy_pixels(width, height, width as usize * 4, bgra, false) },
        hotspot_x,
        hotspot_y,
    };
    shared.send(EngineEvent::CursorChanged(
        tab,
        PageCursor::Image(Arc::new(image)),
    ));
}

unsafe extern "C" fn on_link_hovered(
    context: *mut c_void,
    tab: TabId,
    url: *const c_char,
    url_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, url) = unsafe { (shared(context), string(url, url_length)) };
    shared.send(EngineEvent::LinkHovered(tab, url));
}

unsafe extern "C" fn on_remote_layer_changed(
    context: *mut c_void,
    window: WindowId,
    pane: u32,
    context_id: u32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let context_id = NonZeroU32::new(context_id);
    shared.send(match pane {
        sys::LB_PANE_SPLIT => EngineEvent::SplitLayerChanged(window, context_id),
        sys::LB_PANE_EXTENSION_POPUP => EngineEvent::ExtensionPopupLayerChanged(window, context_id),
        sys::LB_PANE_EXTENSION_SIDEBAR => {
            EngineEvent::ExtensionSidebarLayerChanged(window, context_id)
        }
        _ => EngineEvent::RemoteLayerChanged(window, context_id),
    });
}

/// # Safety
///
/// The characters of the string must be `length` valid bytes, or null.
unsafe fn lb_string(string: sys::LbString) -> Option<String> {
    // SAFETY: The caller passes a valid string.
    unsafe { self::string(string.characters, string.length) }
}

unsafe extern "C" fn on_context_menu(
    context: *mut c_void,
    tab: TabId,
    menu: *const sys::LbContextMenu,
) {
    // SAFETY: The engine calls back with its context and a menu. Its strings are valid for the call.
    let (shared, menu) = unsafe { (shared(context), &*menu) };
    let spelling_guesses = if menu.spelling_guesses.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `spelling_guess_count` guesses.
        unsafe { slice::from_raw_parts(menu.spelling_guesses, menu.spelling_guess_count) }
    };
    let extension_items = if menu.extension_items.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `extension_item_count` items.
        unsafe { slice::from_raw_parts(menu.extension_items, menu.extension_item_count) }
    };
    // SAFETY: Every string of the menu is valid for the call.
    let menu = unsafe {
        ContextMenu {
            kind: match menu.kind {
                sys::LB_CONTEXT_MENU_LINK => ContextMenuKind::Link,
                sys::LB_CONTEXT_MENU_IMAGE => ContextMenuKind::Image,
                sys::LB_CONTEXT_MENU_MEDIA => ContextMenuKind::Media,
                _ => ContextMenuKind::Page,
            },
            position: (menu.x, menu.y),
            is_editable: menu.is_editable,
            selected_text: lb_string(menu.selected_text),
            selected_url: lb_string(menu.selected_url),
            search_label: lb_string(menu.search_label),
            misspelled_word: lb_string(menu.misspelled_word),
            spelling_guesses: spelling_guesses
                .iter()
                .filter_map(|guess| lb_string(*guess))
                .collect(),
            link: lb_string(menu.link_url).map(|_| Link {
                noun: lb_string(menu.link_noun).unwrap_or_else(|| "Link".into()),
            }),
            source_url: lb_string(menu.source_url),
            image_can_be_copied: menu.image_can_be_copied,
            media: (menu.kind == sys::LB_CONTEXT_MENU_MEDIA).then_some(MediaState {
                is_video: menu.media_is_video,
                is_playing: menu.media_is_playing,
                is_muted: menu.media_is_muted,
                has_controls: menu.media_has_controls,
                is_looping: menu.media_is_looping,
                is_fullscreen: menu.media_is_fullscreen,
                can_enter_picture_in_picture: menu.media_can_enter_picture_in_picture,
                is_picture_in_picture: menu.media_is_picture_in_picture,
                playback_rate: (menu.media_playback_rate > 0.).then_some(menu.media_playback_rate),
            }),
            can_inspect_element: menu.can_inspect_element,
            makes_link_to_highlight: menu.makes_link_to_highlight,
            look_up_text: lb_string(menu.look_up_text),
            extension_items: extension_items
                .iter()
                .map(|item| ExtensionMenuItem {
                    extension_id: lb_string(item.extension_id).unwrap_or_default(),
                    extension_name: lb_string(item.extension_name).unwrap_or_default(),
                    id: item.id,
                    parent: item.has_parent.then_some(item.parent_id),
                    kind: match item.kind {
                        sys::LB_EXTENSION_MENU_ITEM_CHECKBOX => ExtensionMenuItemKind::Checkbox,
                        sys::LB_EXTENSION_MENU_ITEM_RADIO => ExtensionMenuItemKind::Radio,
                        sys::LB_EXTENSION_MENU_ITEM_SEPARATOR => ExtensionMenuItemKind::Separator,
                        _ => ExtensionMenuItemKind::Normal,
                    },
                    title: lb_string(item.title).unwrap_or_default(),
                    enabled: item.enabled,
                    checked: item.checked,
                })
                .collect(),
        }
    };
    shared.send(EngineEvent::ContextMenu(tab, menu));
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn on_select_dropdown(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    items: *const sys::LbSelectItem,
    item_count: usize,
) {
    // SAFETY: The engine calls back with its context and `item_count` items. Their strings are valid for the call.
    let (shared, items) = unsafe {
        (
            shared(context),
            if items.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(items, item_count)
            },
        )
    };
    let items = items
        .iter()
        .map(|item| {
            // SAFETY: The strings of the item are valid for the call.
            let (label, value) = unsafe {
                (
                    lb_string(item.label).unwrap_or_default(),
                    lb_string(item.value).unwrap_or_default(),
                )
            };
            match item.kind {
                sys::LB_SELECT_ITEM_GROUP => SelectItem::Group(label),
                sys::LB_SELECT_ITEM_SEPARATOR => SelectItem::Separator,
                sys::LB_SELECT_ITEM_SUGGESTION => SelectItem::Suggestion {
                    id: item.id,
                    label,
                    value,
                },
                _ => SelectItem::Option {
                    id: item.id,
                    label,
                    selected: item.selected,
                    disabled: item.disabled,
                    in_group: item.in_group,
                },
            }
        })
        .collect();
    shared.send(EngineEvent::SelectDropdown(
        tab,
        SelectDropdown {
            request,
            rect: (x, y, width, height),
            items,
        },
    ));
}

unsafe extern "C" fn on_select_dropdown_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::SelectDropdownClosed(tab));
}

unsafe extern "C" fn on_choose_save_path(
    context: *mut c_void,
    request: u64,
    suggested_path: *const c_char,
    suggested_path_length: usize,
) {
    // SAFETY: The engine calls back with its context and a valid string.
    let (shared, suggested_path) = unsafe {
        (
            shared(context),
            string(suggested_path, suggested_path_length),
        )
    };
    shared.send(EngineEvent::ChooseSavePath {
        request,
        suggested_path: suggested_path.unwrap_or_default().into(),
    });
}

unsafe extern "C" fn on_download_finished(
    context: *mut c_void,
    name: *const c_char,
    name_length: usize,
    path: *const c_char,
    path_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, name, path) = unsafe {
        (
            shared(context),
            string(name, name_length),
            string(path, path_length),
        )
    };
    shared.send(EngineEvent::DownloadFinished {
        name: name.unwrap_or_default(),
        path: path.unwrap_or_default().into(),
    });
}

unsafe extern "C" fn on_appearance_settings_changed(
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

unsafe extern "C" fn on_error(context: *mut c_void, message: *const c_char, message_length: usize) {
    // SAFETY: The engine calls back with its context and a valid string.
    let (shared, message) = unsafe { (shared(context), string(message, message_length)) };
    shared.send(EngineEvent::Error(message.unwrap_or_default()));
}
