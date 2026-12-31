use super::*;
use crate::extension_colors::ExtensionColors;

pub(super) unsafe extern "C" fn on_extension_sidebar_opened(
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

pub(super) unsafe extern "C" fn on_extension_sidebar_visibility(
    context: *mut c_void,
    tab: TabId,
    visible: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ExtensionSidebarVisibility { tab, visible });
}

pub(super) unsafe extern "C" fn on_extension_sidebar_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ExtensionSidebarClosed(tab));
}

pub(super) unsafe extern "C" fn on_extension_sidebars_changed(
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

pub(super) unsafe extern "C" fn on_extension_actions_changed(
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
                button: action.has_button.then_some(
                    if action.button == sys::LB_EXTENSION_BUTTON_PAGE_ACTION {
                        ExtensionButton::PageAction
                    } else {
                        ExtensionButton::Action
                    },
                ),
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

pub(super) unsafe extern "C" fn on_extension_popup(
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

pub(super) unsafe extern "C" fn on_choose_extension_file(context: *mut c_void) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ChooseExtensionFile);
}

pub(super) unsafe extern "C" fn on_extension_prompt(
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

pub(super) unsafe extern "C" fn on_extension_permission_prompt_withdrawn(
    context: *mut c_void,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ExtensionPermissionPromptWithdrawn(request));
}

pub(super) unsafe extern "C" fn on_extension_colors_changed(
    context: *mut c_void,
    window: WindowId,
    colors: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, json) = unsafe { (shared(context), lb_string(colors)) };
    match ExtensionColors::parse(&json.unwrap_or_default()) {
        Ok(colors) => shared.send(EngineEvent::ExtensionColors { window, colors }),
        Err(error) => log::error!("Unable to read the colors of an extension: {error}"),
    }
}
