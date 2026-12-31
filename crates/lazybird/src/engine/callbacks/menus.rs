use super::*;

pub(super) unsafe extern "C" fn on_context_menu(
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
            has_selection: menu.has_selection,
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
            extension_menu: menu.extension_menu_id,
            extension_items: extension_menu_items(menu.extension_items, menu.extension_item_count),
            overriding_extension: lb_string(menu.overriding_extension),
            hides_browser_items: menu.hides_browser_items,
        }
    };
    shared.send(EngineEvent::ContextMenu(tab, menu));
}

/// # Safety
///
/// `items` must be `count` items with valid strings, or null.
unsafe fn extension_menu_items(
    items: *const sys::LbExtensionMenuItem,
    count: usize,
) -> Vec<ExtensionMenuItem> {
    // SAFETY: The caller passes `count` valid items.
    unsafe { slice_or_empty(items, count) }
        .iter()
        .map(|item| {
            // SAFETY: The caller passes items with valid strings.
            let text = |string| unsafe { lb_string(string) }.unwrap_or_default();
            ExtensionMenuItem {
                extension_id: text(item.extension_id),
                extension_name: text(item.extension_name),
                id: item.id,
                parent: item.has_parent.then_some(item.parent_id),
                kind: match item.r#type {
                    sys::LB_EXTENSION_MENU_ITEM_CHECKBOX => ExtensionMenuItemKind::Checkbox,
                    sys::LB_EXTENSION_MENU_ITEM_RADIO => ExtensionMenuItemKind::Radio,
                    sys::LB_EXTENSION_MENU_ITEM_SEPARATOR => ExtensionMenuItemKind::Separator,
                    _ => ExtensionMenuItemKind::Normal,
                },
                title: text(item.title),
                enabled: item.enabled,
                checked: item.checked,
                icon: (!item.icon_png.is_null() && item.icon_png_length > 0).then(|| {
                    // SAFETY: The icon is `icon_png_length` bytes, valid for the call.
                    let png = unsafe { slice::from_raw_parts(item.icon_png, item.icon_png_length) };
                    Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::PNG,
                        png.to_vec(),
                    ))
                }),
            }
        })
        .collect()
}

pub(super) unsafe extern "C" fn on_extension_menu_icons_changed(
    context: *mut c_void,
    tab: TabId,
    menu: u64,
    items: *const sys::LbExtensionMenuItem,
    item_count: usize,
) {
    // SAFETY: The engine calls back with its context and `item_count` items. All strings are valid for the call.
    let (shared, items) = unsafe { (shared(context), extension_menu_items(items, item_count)) };
    let icons = items
        .into_iter()
        .filter_map(|item| Some((item.id, item.icon?)))
        .collect();
    shared.send(EngineEvent::ExtensionMenuIcons { tab, menu, icons });
}

pub(super) unsafe extern "C" fn on_extension_menu_changed(
    context: *mut c_void,
    tab: TabId,
    menu: u64,
    extension_id: sys::LbString,
    items: *const sys::LbExtensionMenuItem,
    item_count: usize,
) {
    // SAFETY: The engine calls back with its context and `item_count` items. All strings are valid for the call.
    let (shared, extension_id, items) = unsafe {
        (
            shared(context),
            lb_string(extension_id),
            extension_menu_items(items, item_count),
        )
    };
    shared.send(EngineEvent::ExtensionMenuChanged {
        tab,
        menu,
        extension_id: extension_id.unwrap_or_default(),
        items,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe extern "C" fn on_select_dropdown(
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

pub(super) unsafe extern "C" fn on_select_dropdown_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::SelectDropdownClosed(tab));
}
