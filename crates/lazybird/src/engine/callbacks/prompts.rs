use super::*;

pub(super) unsafe extern "C" fn on_authentication(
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

pub(super) unsafe extern "C" fn on_authentication_cancelled(
    context: *mut c_void,
    tab: TabId,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::AuthenticationCancelled { tab, request });
}

pub(super) unsafe extern "C" fn on_permission_prompt(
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

pub(super) unsafe extern "C" fn on_permission_prompt_cancelled(
    context: *mut c_void,
    tab: TabId,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PermissionPromptCancelled { tab, request });
}

pub(super) unsafe extern "C" fn on_dialog(
    context: *mut c_void,
    tab: TabId,
    kind: u32,
    frame_origin: sys::LbString,
    message: sys::LbString,
    default_text: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, frame_origin, message, default_text) = unsafe {
        (
            shared(context),
            lb_string(frame_origin),
            lb_string(message),
            lb_string(default_text),
        )
    };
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
            speaker: match frame_origin {
                None => DialogSpeaker::Page,
                Some(origin) if origin.is_empty() => DialogSpeaker::OpaqueOrigin,
                Some(origin) => DialogSpeaker::Frame(origin),
            },
            message: message.unwrap_or_default(),
            default_text: default_text.unwrap_or_default(),
        },
    ));
}

pub(super) unsafe extern "C" fn on_file_picker(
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

pub(super) unsafe extern "C" fn on_date_picker(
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

pub(super) unsafe extern "C" fn on_question_withdrawn(context: *mut c_void, tab: TabId, kind: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let question = match kind {
        sys::LB_PAGE_QUESTION_DATE_PICKER => PageQuestion::DatePicker,
        sys::LB_PAGE_QUESTION_FILE_PICKER => PageQuestion::FilePicker,
        sys::LB_PAGE_QUESTION_COLOR_PICKER => PageQuestion::ColorPicker,
        _ => PageQuestion::Dialog,
    };
    shared.send(EngineEvent::QuestionWithdrawn(tab, question));
}

pub(super) unsafe extern "C" fn on_color_picker(
    context: *mut c_void,
    tab: TabId,
    picker: u64,
    color: u32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ColorPicker(tab, picker, gpui::rgba(color)));
}

pub(super) unsafe extern "C" fn on_external_url_confirmation(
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

pub(super) unsafe extern "C" fn on_paste_confirmation(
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

pub(super) unsafe extern "C" fn on_paste_confirmation_cancelled(
    context: *mut c_void,
    tab: TabId,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasteConfirmationCancelled { tab, request });
}
