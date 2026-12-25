/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include "Engine.h"
#include "View.h"

namespace Lazybird {

void View::install_passkey_hooks()
{
    auto const& callbacks = m_engine.callbacks();

    on_request_passkey_choice = [this](WebView::PasskeyChoiceKind kind, String const& rp_id, Vector<Utf16String> const& options, WebView::PasskeyChoiceCallback on_choice) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_CHOICE);
        m_passkey_step->on_choice = move(on_choice);
        auto lb_kind = [&] {
            switch (kind) {
            case WebView::PasskeyChoiceKind::Account:
                return LB_PASSKEY_CHOICE_ACCOUNT;
            case WebView::PasskeyChoiceKind::AccountOrSecurityKey:
                return LB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY;
            case WebView::PasskeyChoiceKind::AccountForFormControl:
                return LB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL;
            case WebView::PasskeyChoiceKind::Authenticator:
                return LB_PASSKEY_CHOICE_AUTHENTICATOR;
            case WebView::PasskeyChoiceKind::OtherWaysToSignIn:
                return LB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN;
            case WebView::PasskeyChoiceKind::OtherWaysToCreate:
                return LB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE;
            case WebView::PasskeyChoiceKind::PasskeysNotRead:
                return LB_PASSKEY_CHOICE_PASSKEYS_NOT_READ;
            }
            VERIFY_NOT_REACHED();
        }();
        Vector<ByteString> option_strings;
        for (auto const& option : options)
            option_strings.append(option.to_byte_string());
        send_passkey_prompt(id, LB_PASSKEY_STEP_CHOICE, lb_kind, rp_id, option_strings);
    };

    on_request_security_key_prompt = [this](WebView::SecurityKeyPromptKind kind, String const& rp_id, ReadonlyBytes qr_code, Function<void()> on_cancel) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_SECURITY_KEY);
        m_passkey_step->on_cancel = move(on_cancel);
        auto lb_kind = kind == WebView::SecurityKeyPromptKind::SignIn ? LB_SECURITY_KEY_SIGN_IN : LB_SECURITY_KEY_CREATE_PASSKEY;
        send_passkey_prompt(id, LB_PASSKEY_STEP_SECURITY_KEY, lb_kind, rp_id, {}, qr_code);
    };

    on_update_phone_prompt = [this, &callbacks](WebView::PhonePromptState state) {
        auto lb_state = [&] {
            switch (state) {
            case WebView::PhonePromptState::ShowsQRCode:
                return LB_PHONE_SHOWS_QR_CODE;
            case WebView::PhonePromptState::BluetoothIsOff:
                return LB_PHONE_BLUETOOTH_IS_OFF;
            case WebView::PhonePromptState::BluetoothIsNotAllowed:
                return LB_PHONE_BLUETOOTH_IS_NOT_ALLOWED;
            case WebView::PhonePromptState::NoBluetooth:
                return LB_PHONE_NO_BLUETOOTH;
            case WebView::PhonePromptState::Connecting:
                return LB_PHONE_CONNECTING;
            case WebView::PhonePromptState::WaitingForUser:
                return LB_PHONE_WAITING_FOR_USER;
            }
            VERIFY_NOT_REACHED();
        }();
        callbacks.passkey_phone_state(callbacks.context, m_tab_id, lb_state);
    };

    on_request_pin = [this](WebView::PinPromptReason reason, String const& rp_id, Function<void(Optional<String>)> on_pin) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_PIN);
        m_passkey_step->on_pin = move(on_pin);
        auto lb_reason = [&] {
            switch (reason) {
            case WebView::PinPromptReason::SecurityKeyRequired:
                return LB_PIN_SECURITY_KEY_REQUIRED;
            case WebView::PinPromptReason::SecurityKeyWrong:
                return LB_PIN_SECURITY_KEY_WRONG;
            case WebView::PinPromptReason::NewBrowserPin:
                return LB_PIN_NEW_BROWSER_PIN;
            case WebView::PinPromptReason::BrowserPinRequired:
                return LB_PIN_BROWSER_PIN_REQUIRED;
            case WebView::PinPromptReason::BrowserPinWrong:
                return LB_PIN_BROWSER_PIN_WRONG;
            }
            VERIFY_NOT_REACHED();
        }();
        send_passkey_prompt(id, LB_PASSKEY_STEP_PIN, lb_reason, rp_id);
    };

    on_show_passkey_message = [this](WebView::PasskeyMessage message, String const& rp_id) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_MESSAGE);
        auto lb_message = [&] {
            switch (message) {
            case WebView::PasskeyMessage::SecurityKeyHasNoPasskey:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_HAS_NO_PASSKEY;
            case WebView::PasskeyMessage::SecurityKeyAlreadyHasPasskey:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY;
            case WebView::PasskeyMessage::SecurityKeyPinBlocked:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED;
            case WebView::PasskeyMessage::SecurityKeyNotSupported:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED;
            case WebView::PasskeyMessage::PhoneHasNoPasskey:
                return LB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY;
            case WebView::PasskeyMessage::PhoneAlreadyHasPasskey:
                return LB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY;
            case WebView::PasskeyMessage::PhoneNotSupported:
                return LB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED;
            }
            VERIFY_NOT_REACHED();
        }();
        send_passkey_prompt(id, LB_PASSKEY_STEP_MESSAGE, lb_message, rp_id);
    };

    on_dismiss_passkey_prompt = [this, &callbacks] {
        // A message stays until the user closes it.
        if (!m_passkey_step.has_value() || m_passkey_step->step == LB_PASSKEY_STEP_MESSAGE)
            return;
        auto step = m_passkey_step.release_value();
        // Do not call on_cancel. The security key prompt calls it only when the user cancels the prompt, and the user
        // did not.
        if (step.on_choice)
            step.on_choice({});
        if (step.on_pin)
            step.on_pin({});
        callbacks.passkey_prompt_dismissed(callbacks.context, m_tab_id);
    };
}

u64 View::begin_passkey_step(LbPasskeyStep step)
{
    if (m_passkey_step.has_value()) {
        auto previous = m_passkey_step.release_value();
        if (previous.on_choice)
            previous.on_choice({});
        if (previous.on_pin)
            previous.on_pin({});
        if (previous.on_cancel)
            previous.on_cancel();
    }
    auto id = m_next_question_id++;
    m_passkey_step = PendingPasskeyStep { .id = id, .step = step, .on_choice = {}, .on_pin = {}, .on_cancel = {} };
    return id;
}

void View::send_passkey_prompt(u64 request_id, LbPasskeyStep step, u32 kind, String const& site, Vector<ByteString> const& options, ReadonlyBytes qr_code)
{
    auto site_string = site.to_byte_string();
    Vector<LbString> option_strings;
    for (auto const& option : options)
        option_strings.append({ option.characters(), option.length() });
    LbPasskeyPrompt prompt {
        .request_id = request_id,
        .step = static_cast<uint32_t>(step),
        .kind = kind,
        .site = { site_string.characters(), site_string.length() },
        .options = option_strings.data(),
        .option_count = option_strings.size(),
        .qr_code = qr_code.data(),
        .qr_code_length = qr_code.size(),
    };
    auto const& callbacks = m_engine.callbacks();
    callbacks.passkey_prompt(callbacks.context, m_tab_id, &prompt);
}

void View::answer_passkey_prompt(u64 request_id, bool answered, u32 choice, Optional<String> pin)
{
    if (!m_passkey_step.has_value() || m_passkey_step->id != request_id)
        return;
    // An answer can start the next step at once. So remove this step before its callback runs.
    auto step = m_passkey_step.release_value();
    switch (step.step) {
    case LB_PASSKEY_STEP_CHOICE:
        if (step.on_choice)
            step.on_choice(answered ? Optional<u32> { choice } : Optional<u32> {});
        break;
    case LB_PASSKEY_STEP_SECURITY_KEY:
        if (!answered && step.on_cancel)
            step.on_cancel();
        break;
    case LB_PASSKEY_STEP_PIN:
        if (step.on_pin)
            step.on_pin(answered ? move(pin) : Optional<String> {});
        break;
    case LB_PASSKEY_STEP_MESSAGE:
        break;
    }
}

}
