//! All steps of a WebAuthn ceremony share one card at the top of the page area, where a permission prompt goes. Each
//! step replaces the step before it. Each ceremony belongs to its tab and shows only while the tab shows.

use gpui::{
    AnyElement, Bounds, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, MouseButton,
    SharedString, Subscription, Window, anchored, canvas, deferred, div, fill, point, prelude::*,
    px, size,
};
use gpui_component::{
    Disableable as _, Icon,
    button::{Button, ButtonVariants as _},
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use super::click_delay::ClickDelay;
use crate::browser::Browser;
use crate::{
    engine::{
        PasskeyAnswer, PasskeyChoiceKind, PasskeyMessage, PasskeyPrompt, PasskeyStep, PhoneState,
        PinReason, QrCode, TabId,
    },
    theme::Theme,
};

const CARD_WIDTH: f32 = 352.;
/// The list also shows half of the next option. So the user sees that the list scrolls.
const OPTIONS_SHOWN_AT_ONCE: usize = 6;
const OPTION_ROW_HEIGHT: f32 = 34.;
/// The side of the QR code, including the light border that a reader needs.
const QR_CODE_SIDE: f32 = 208.;
const QR_CODE_QUIET_ZONE: usize = 4;

pub(in crate::browser) struct PasskeyState {
    prompt: PasskeyPrompt,
    phone_state: PhoneState,
    pin: Option<Entity<InputState>>,
    /// The user types a new PIN twice. A mistyped PIN would cost the user the passkeys that it keeps.
    pin_again: Option<Entity<InputState>>,
    focus: FocusHandle,
    /// `None` until the step shows.
    click_delay: Option<ClickDelay>,
    _subscriptions: Vec<Subscription>,
}

impl PasskeyState {
    pub(in crate::browser) fn prompt(&self) -> &PasskeyPrompt {
        &self.prompt
    }

    fn focus_target(&self, cx: &gpui::App) -> FocusHandle {
        match &self.pin {
            Some(pin) => pin.focus_handle(cx),
            None => self.focus.clone(),
        }
    }

    fn takes_clicks(&self) -> bool {
        self.click_delay.as_ref().is_some_and(ClickDelay::is_over)
    }

    /// While this step shows, the user can go on typing in the page's form field.
    fn leaves_keyboard_to_page(&self) -> bool {
        matches!(
            self.prompt.step,
            PasskeyStep::Choice {
                kind: PasskeyChoiceKind::AccountForFormControl,
                ..
            }
        )
    }

    fn can_submit_pin(&self, cx: &gpui::App) -> bool {
        let (PasskeyStep::Pin(reason), Some(pin)) = (&self.prompt.step, &self.pin) else {
            return false;
        };
        let pin = pin.read(cx).value();
        // Ladybird and security keys count the code points of the PIN. The composed form of a PIN has the fewest code
        // points.
        if pin.chars().count() < reason.shortest_pin() {
            return false;
        }
        self.pin_again
            .as_ref()
            .is_none_or(|again| again.read(cx).value() == pin)
    }
}

impl Browser {
    pub(in crate::browser) fn show_passkey_prompt(
        &mut self,
        tab: TabId,
        prompt: PasskeyPrompt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = prompt.request;
        let mut subscriptions = Vec::new();
        let mut pin_field = |placeholder: &'static str, cx: &mut Context<Self>| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder(placeholder)
            });
            subscriptions.push(cx.subscribe_in(
                &field,
                window,
                move |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.submit_passkey_pin(tab, request, window, cx)
                    }
                    InputEvent::Change => cx.notify(),
                    InputEvent::Focus | InputEvent::Blur => {}
                },
            ));
            field
        };
        let (pin, pin_again) = match prompt.step {
            PasskeyStep::Pin(reason) => (
                Some(pin_field("PIN", cx)),
                (reason == PinReason::NewBrowserPin).then(|| pin_field("PIN again", cx)),
            ),
            _ => (None, None),
        };
        let state = PasskeyState {
            prompt,
            phone_state: PhoneState::ShowsQrCode,
            pin,
            pin_again,
            focus: cx.focus_handle(),
            click_delay: None,
            _subscriptions: subscriptions,
        };
        let takes_focus = !state.leaves_keyboard_to_page();
        let focus = state.focus_target(cx);
        let Some(tab_state) = self.tab_mut(tab) else {
            return;
        };
        tab_state.passkey = Some(state);
        self.passkey_prompt_shown(tab, cx);
        if takes_focus && self.active_tab == Some(tab) {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    pub(in crate::browser) fn passkey_prompt_shown(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.active_tab != Some(tab) {
            return;
        }
        if let Some(state) = self.tab_mut(tab).and_then(|tab| tab.passkey.as_mut()) {
            state.click_delay = Some(ClickDelay::start(cx));
        }
    }

    fn click_passkey_option(
        &mut self,
        tab: TabId,
        request: u64,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .tab_mut(tab)
            .and_then(|tab| tab.passkey.as_ref())
            .is_some_and(PasskeyState::takes_clicks)
        {
            let answer = PasskeyAnswer::Choice(index as u32);
            self.answer_passkey_prompt(tab, request, answer, window, cx);
        }
    }

    pub(in crate::browser) fn passkey_phone_state_changed(
        &mut self,
        tab: TabId,
        phone_state: PhoneState,
        cx: &mut Context<Self>,
    ) {
        if let Some(state) = self.tab_mut(tab).and_then(|tab| tab.passkey.as_mut()) {
            state.phone_state = phone_state;
        }
        cx.notify();
    }

    /// The ceremony went on without the current step. A message step stays until the user closes it.
    pub(in crate::browser) fn dismiss_passkey_prompt(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_state) = self.tab_mut(tab) else {
            return;
        };
        if tab_state
            .passkey
            .as_ref()
            .is_some_and(|state| !matches!(state.prompt.step, PasskeyStep::Message(_)))
        {
            let state = tab_state.passkey.take();
            self.focus_page_after_passkey(tab, state, window, cx);
        }
        cx.notify();
    }

    pub(in crate::browser) fn answer_passkey_prompt(
        &mut self,
        tab: TabId,
        request: u64,
        answer: PasskeyAnswer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The user can answer a step just as the next one replaces it.
        let Some(state) = self
            .tab_mut(tab)
            .and_then(|tab| tab.passkey.take_if(|state| state.prompt.request == request))
        else {
            return;
        };
        if let Some(engine) = &self.engine {
            engine.answer_passkey_prompt(tab, request, answer);
        }
        self.focus_page_after_passkey(tab, Some(state), window, cx);
        cx.notify();
    }

    fn submit_passkey_pin(
        &mut self,
        tab: TabId,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.tab_mut(tab).and_then(|tab| tab.passkey.as_ref()) else {
            return;
        };
        if state.prompt.request != request || !state.can_submit_pin(cx) {
            return;
        }
        let pin = state
            .pin
            .as_ref()
            .map(|pin| pin.read(cx).value().to_string())
            .unwrap_or_default();
        self.answer_passkey_prompt(tab, request, PasskeyAnswer::Pin(pin), window, cx);
    }

    fn focus_page_after_passkey(
        &self,
        tab: TabId,
        state: Option<PasskeyState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = state else {
            return;
        };
        let had_focus = state.focus.contains_focused(window, cx)
            || state
                .pin
                .iter()
                .chain(&state.pin_again)
                .any(|field| field.focus_handle(cx).is_focused(window));
        if had_focus && self.active_tab == Some(tab) {
            window.focus(&self.page_focus, cx);
        }
    }

    pub(in crate::browser) fn render_passkey_prompt(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.active_tab()?;
        let state = tab.passkey.as_ref()?;
        let tab_id = tab.id;
        let request = state.prompt.request;
        let origin = self.page_state.borrow().origin()?;
        let site = state.prompt.site.clone();
        let takes_clicks = state.takes_clicks();

        let cancel = |label: &'static str, cx: &mut Context<Self>| {
            Button::new("passkey-cancel")
                .debug_selector(|| "passkey-cancel".into())
                .label(label)
                .ghost()
                .w_full()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.answer_passkey_prompt(tab_id, request, PasskeyAnswer::Nothing, window, cx)
                }))
                .into_any_element()
        };

        let (icon, title, body, content): (IconName, SharedString, Option<SharedString>, Vec<AnyElement>) =
            match &state.prompt.step {
                PasskeyStep::Choice { options, .. } if options.is_empty() => {
                    (
                        IconName::KeyRound,
                        format!("No passkey for {site}").into(),
                        Some(
                            "Passkeys from other browsers and from iCloud Keychain aren't available in Lazybird. Sign in \
                             another way, then create a passkey here."
                                .into(),
                        ),
                        vec![cancel("OK", cx)],
                    )
                }
                PasskeyStep::Choice { kind, options } => {
                    let other_ways = matches!(
                        kind,
                        PasskeyChoiceKind::OtherWaysToSignIn
                            | PasskeyChoiceKind::OtherWaysToCreate
                            | PasskeyChoiceKind::PasskeysNotRead
                    );
                    let creating = matches!(
                        kind,
                        PasskeyChoiceKind::Authenticator | PasskeyChoiceKind::OtherWaysToCreate
                    );
                    let body = match kind {
                        PasskeyChoiceKind::PasskeysNotRead => {
                            "Lazybird couldn't read your passkeys from the keychain."
                        }
                        _ if other_ways => "Lazybird couldn't confirm that it's you.",
                        _ if creating => "Choose where to keep the passkey.",
                        _ => "Choose a passkey to sign in with.",
                    };
                    let title: SharedString = if creating {
                        format!("Create a passkey for {site}").into()
                    } else {
                        format!("Sign in to {site}").into()
                    };
                    let last = options.len() - 1;
                    let rows = options.iter().enumerate().map(|(index, option)| {
                        let icon = if creating || other_ways {
                            if index == 0 {
                                IconName::KeyRound
                            } else {
                                IconName::Usb
                            }
                        } else if *kind == PasskeyChoiceKind::AccountOrSecurityKey && index == last {
                            IconName::Usb
                        } else {
                            IconName::User
                        };
                        // The security key is a different way to sign in from the passkeys above it. So a line
                        // separates it.
                        let separated = icon == IconName::Usb && !creating && !other_ways;
                        div()
                            .when(separated, |this| {
                                this.mt_1().pt_1().border_t_1().border_color(theme.border)
                            })
                            .child(
                                div()
                                    .id(("passkey-option", index))
                                    .debug_selector(move || format!("passkey-option-{index}"))
                                    .h(px(OPTION_ROW_HEIGHT))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .rounded_md()
                                    .when(takes_clicks, |this| this.hover(|this| this.bg(theme.hover)))
                                    .when(!takes_clicks, |this| this.opacity(0.5))
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_color(theme.muted_text)
                                            .child(Icon::new(icon).size(px(16.))),
                                    )
                                    .child(div().flex_1().min_w_0().truncate().child(option.clone()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.click_passkey_option(tab_id, request, index, window, cx)
                                    })),
                            )
                    });
                    let list = div()
                        .id("passkey-options")
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .when(options.len() > OPTIONS_SHOWN_AT_ONCE, |this| {
                            this.max_h(px(OPTION_ROW_HEIGHT * (OPTIONS_SHOWN_AT_ONCE as f32 + 0.5)))
                                .overflow_y_scroll()
                        })
                        .children(rows)
                        .into_any_element();
                    (IconName::KeyRound, title, Some(body.into()), vec![list, cancel("Cancel", cx)])
                }
                PasskeyStep::SecurityKey { creating, qr_code } => {
                    let title: SharedString = if *creating {
                        format!("Create a passkey for {site}").into()
                    } else {
                        format!("Sign in to {site}").into()
                    };
                    let body = if qr_code.is_some() {
                        "Scan this code with the camera of your phone, or connect your security key and touch it."
                    } else {
                        "Connect your security key and touch it."
                    };
                    let phone_status = match state.phone_state {
                        PhoneState::ShowsQrCode => None,
                        PhoneState::BluetoothIsOff => {
                            Some("Turn on Bluetooth on this computer to use your phone.")
                        }
                        PhoneState::BluetoothIsNotAllowed => Some(
                            "Allow Lazybird to use Bluetooth in System Settings to use your phone.",
                        ),
                        PhoneState::NoBluetooth => {
                            Some("This computer has no Bluetooth, so it can't use your phone.")
                        }
                        PhoneState::Connecting => Some("Connecting to your phone\u{2026}"),
                        PhoneState::WaitingForUser => Some("Continue on your phone."),
                    };
                    let picture = match (qr_code, phone_status) {
                        // After a phone scans the code, it does not need the code again. No other phone can use the
                        // code. So show the status in place of the code.
                        (Some(_), Some(status)) => div()
                            .py_2()
                            .text_center()
                            .text_color(theme.muted_text)
                            .whitespace_normal()
                            .child(status)
                            .into_any_element(),
                        (Some(qr_code), None) => div()
                            .flex()
                            .justify_center()
                            .child(render_qr_code(qr_code.clone()))
                            .into_any_element(),
                        (None, _) => div()
                            .py_3()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .size(px(56.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(theme.hover)
                                    .border_2()
                                    .border_color(theme.accent.opacity(0.4))
                                    .text_color(theme.accent)
                                    .child(Icon::new(IconName::Usb).size(px(24.))),
                            )
                            .into_any_element(),
                    };
                    (IconName::KeyRound, title, Some(body.into()), vec![picture, cancel("Cancel", cx)])
                }
                PasskeyStep::Pin(reason) => {
                    let (title, body): (SharedString, SharedString) = match reason {
                        PinReason::SecurityKeyRequired | PinReason::SecurityKeyWrong => (
                            "Enter the PIN of your security key".into(),
                            format!("Your security key needs its PIN for {site}.").into(),
                        ),
                        PinReason::NewBrowserPin => (
                            "Choose a PIN for your passkeys".into(),
                            format!(
                                "Lazybird asks for this PIN each time you use a passkey that it keeps. Use at least {} \
                                 characters. If you forget the PIN, those passkeys are lost.",
                                reason.shortest_pin()
                            )
                            .into(),
                        ),
                        PinReason::BrowserPinRequired | PinReason::BrowserPinWrong => (
                            "Enter the PIN of your passkeys".into(),
                            format!("Lazybird needs the PIN of your passkeys for {site}.").into(),
                        ),
                    };
                    let mut content: Vec<AnyElement> = state
                        .pin
                        .iter()
                        .chain(&state.pin_again)
                        .map(|field| Input::new(field).h(px(30.)).into_any_element())
                        .collect();
                    let error = match reason {
                        PinReason::SecurityKeyWrong => Some("That PIN wasn't correct. Try again."),
                        PinReason::BrowserPinWrong => Some(
                            "That PIN wasn't correct. Try again. If you forgot the PIN, remove your passkeys in the \
                             settings to choose a new one.",
                        ),
                        _ => None,
                    };
                    if let Some(error) = error {
                        content.push(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.warning)
                                .whitespace_normal()
                                .child(error)
                                .into_any_element(),
                        );
                    }
                    let can_submit = state.can_submit_pin(cx);
                    content.push(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(cancel("Cancel", cx)))
                            .child(
                                div().flex_1().child(
                                    Button::new("passkey-continue").debug_selector(|| "passkey-continue".into())
                                        .label("Continue")
                                        .primary()
                                        .w_full()
                                        .disabled(!can_submit)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.submit_passkey_pin(tab_id, request, window, cx)
                                        })),
                                ),
                            )
                            .into_any_element(),
                    );
                    (IconName::KeyRound, title, Some(body), content)
                }
                PasskeyStep::Message(message) => {
                    let (title, body): (SharedString, Option<SharedString>) = match message {
                        PasskeyMessage::SecurityKeyHasNoPasskey => (
                            format!("No passkey for {site} on this security key").into(),
                            Some("Sign in another way, or use the security key that has your passkey for this site.".into()),
                        ),
                        PasskeyMessage::SecurityKeyAlreadyHasPasskey => (
                            "This security key already has your passkey".into(),
                            Some(format!("It has a passkey for your account on {site}, so it needs no other.").into()),
                        ),
                        PasskeyMessage::SecurityKeyPinBlocked => (
                            "This security key takes no more PINs".into(),
                            Some(
                                "Remove the key and connect it again to try once more. After too many wrong PINs, a key \
                                 must be reset before it works again."
                                    .into(),
                            ),
                        ),
                        PasskeyMessage::SecurityKeyNotSupported => {
                            (format!("This security key can't do what {site} asks for").into(), None)
                        }
                        PasskeyMessage::PhoneHasNoPasskey => (
                            format!("No passkey for {site} on this phone").into(),
                            Some("Sign in another way, or use the device that has your passkey for this site.".into()),
                        ),
                        PasskeyMessage::PhoneAlreadyHasPasskey => (
                            "This phone already has your passkey".into(),
                            Some(format!("It has a passkey for your account on {site}, so it needs no other.").into()),
                        ),
                        PasskeyMessage::PhoneNotSupported => {
                            (format!("This phone can't do what {site} asks for").into(), None)
                        }
                    };
                    (IconName::TriangleAlert, title, body, vec![cancel("OK", cx)])
                }
            };

        let leaves_keyboard_to_page = state.leaves_keyboard_to_page();
        let card = div()
            // A press on one step and a release on the next is no click, since their buttons have different IDs.
            .id(("passkey-prompt", request))
            .debug_selector(|| "passkey-prompt".into())
            .track_focus(&state.focus)
            .key_context("PasskeyPrompt")
            .occlude()
            .w(px(CARD_WIDTH))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_xl()
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(leaves_keyboard_to_page, |this| {
                this.on_mouse_down_out(cx.listener(move |this, _, window, cx| {
                    this.answer_passkey_prompt(tab_id, request, PasskeyAnswer::Nothing, window, cx)
                }))
            })
            .on_action(cx.listener(move |this, _: &input::Escape, window, cx| {
                this.answer_passkey_prompt(tab_id, request, PasskeyAnswer::Nothing, window, cx)
            }))
            // Nothing else moves the keyboard between the two fields of a new PIN. So Tab moves it here.
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key != "tab" {
                    return;
                }
                let Some(state) = this.tab_mut(tab_id).and_then(|tab| tab.passkey.as_ref()) else {
                    return;
                };
                let (Some(pin), Some(again)) = (&state.pin, &state.pin_again) else {
                    return;
                };
                let next = if pin.focus_handle(cx).is_focused(window) {
                    again.focus_handle(cx)
                } else {
                    pin.focus_handle(cx)
                };
                window.focus(&next, cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.answer_passkey_prompt(tab_id, request, PasskeyAnswer::Nothing, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .size(px(32.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .bg(theme.hover)
                            .text_color(if icon == IconName::TriangleAlert {
                                theme.warning
                            } else {
                                theme.accent
                            })
                            .child(Icon::new(icon).size(px(18.))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .whitespace_normal()
                                    .child(title),
                            )
                            .when_some(body, |this, body| {
                                this.child(
                                    div()
                                        .text_color(theme.muted_text)
                                        .whitespace_normal()
                                        .child(body),
                                )
                            }),
                    ),
            )
            .children(content);

        Some(
            deferred(
                anchored()
                    .position(origin + point(px(12.), px(8.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// A reader needs dark modules on white, with a light border, whatever the theme.
fn render_qr_code(qr_code: QrCode) -> AnyElement {
    div()
        .size(px(QR_CODE_SIDE))
        .rounded_lg()
        .bg(gpui::white())
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let scale = window.scale_factor();
                    let modules_across = (qr_code.size + 2 * QR_CODE_QUIET_ZONE) as f32;
                    let unit = bounds.size.width.as_f32() / modules_across;
                    // Each module ends on the device pixel where the next module starts. So no light line shows
                    // between two dark modules.
                    let edge = |index: usize| {
                        ((index + QR_CODE_QUIET_ZONE) as f32 * unit * scale).round() / scale
                    };
                    for y in 0..qr_code.size {
                        for x in 0..qr_code.size {
                            if !qr_code.modules[y * qr_code.size + x] {
                                continue;
                            }
                            let (left, top) = (edge(x), edge(y));
                            let (right, bottom) = (edge(x + 1), edge(y + 1));
                            window.paint_quad(fill(
                                Bounds::new(
                                    bounds.origin + point(px(left), px(top)),
                                    size(px(right - left), px(bottom - top)),
                                ),
                                gpui::black(),
                            ));
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}
