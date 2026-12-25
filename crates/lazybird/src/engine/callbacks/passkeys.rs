use super::*;

pub(super) unsafe extern "C" fn on_passkey_prompt(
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

pub(super) unsafe extern "C" fn on_passkey_phone_state(
    context: *mut c_void,
    tab: TabId,
    state: u32,
) {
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

pub(super) unsafe extern "C" fn on_passkey_prompt_dismissed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasskeyPromptDismissed(tab));
}
