//! The card shows one request at a time. Each request belongs to its tab and shows only while the tab shows. Ladybird's
//! own prompt does the same.

use std::time::Duration;

use gpui::{
    AnyElement, Context, SharedString, Task, Window, anchored, deferred, div, point, prelude::*, px,
};
use gpui_component::{
    Disableable as _, Icon,
    button::{Button, ButtonVariants as _},
};
use gpui_kit_assets::IconName;

use crate::browser::Browser;
use crate::{
    engine::{Permission, PermissionOutcome, PermissionPrompt, TabId},
    theme::Theme,
};

const CARD_WIDTH: f32 = 340.;
/// A prompt ignores clicks for this time after it shows. So a click meant for the page, or for the prompt before it,
/// cannot answer it.
const CLICK_DELAY: Duration = Duration::from_millis(500);

pub(in crate::browser) struct PendingPermission {
    prompt: PermissionPrompt,
    device: Option<String>,
    takes_clicks: bool,
    _click_delay: Option<Task<()>>,
}

impl PendingPermission {
    pub(in crate::browser) fn prompt(&self) -> &PermissionPrompt {
        &self.prompt
    }
}

fn feature_text(permission: Permission) -> &'static str {
    match permission {
        Permission::Camera => "use your camera",
        Permission::Geolocation => "know your location",
        Permission::Microphone => "use your microphone",
        Permission::Notifications => "send you notifications",
    }
}

fn feature_icon(permission: Permission) -> IconName {
    match permission {
        Permission::Camera => IconName::Camera,
        Permission::Geolocation => IconName::MapPin,
        Permission::Microphone => IconName::Mic,
        Permission::Notifications => IconName::Bell,
    }
}

impl Browser {
    pub(in crate::browser) fn show_permission_prompt(
        &mut self,
        tab: TabId,
        prompt: PermissionPrompt,
        cx: &mut Context<Self>,
    ) {
        let device = prompt
            .devices
            .iter()
            .find(|device| device.is_default)
            .or(prompt.devices.first())
            .map(|device| device.id.clone());
        let Some(pending) = self.tab_mut(tab).map(|tab| &mut tab.permission_prompts) else {
            return;
        };
        pending.push(PendingPermission {
            prompt,
            device,
            takes_clicks: false,
            _click_delay: None,
        });
        if pending.len() == 1 {
            self.permission_prompt_shown(tab, cx);
        }
        cx.notify();
    }

    pub(in crate::browser) fn cancel_permission_prompt(
        &mut self,
        tab: TabId,
        request: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.tab_mut(tab).map(|tab| &mut tab.permission_prompts) else {
            return;
        };
        let was_first = pending
            .first()
            .is_some_and(|first| first.prompt.request == request);
        pending.retain(|pending| pending.prompt.request != request);
        if was_first {
            self.permission_prompt_shown(tab, cx);
        }
        cx.notify();
    }

    pub(in crate::browser) fn permission_prompt_shown(
        &mut self,
        tab: TabId,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab != Some(tab) {
            return;
        }
        let Some(pending) = self
            .tab_mut(tab)
            .and_then(|tab| tab.permission_prompts.first_mut())
        else {
            return;
        };
        let request = pending.prompt.request;
        pending.takes_clicks = false;
        pending._click_delay = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLICK_DELAY).await;
            this.update(cx, |this, cx| {
                if let Some(pending) = this.shown_permission_prompt(tab, request) {
                    pending.takes_clicks = true;
                }
                cx.notify();
            })
            .ok();
        }));
        if let Some(engine) = &self.engine {
            engine.permission_prompt_shown(tab, request);
        }
    }

    /// Returns `None` when another request shows in the tab, or none.
    fn shown_permission_prompt(
        &mut self,
        tab: TabId,
        request: u64,
    ) -> Option<&mut PendingPermission> {
        self.tab_mut(tab)?
            .permission_prompts
            .first_mut()
            .filter(|pending| pending.prompt.request == request)
    }

    fn click_permission_prompt(
        &mut self,
        tab: TabId,
        request: u64,
        outcome: PermissionOutcome,
        open_system_settings: bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .shown_permission_prompt(tab, request)
            .is_some_and(|pending| pending.takes_clicks)
        {
            self.answer_permission_prompt(tab, outcome, open_system_settings, cx);
        }
    }

    /// Answers the prompt that shows in the tab.
    pub(in crate::browser) fn answer_permission_prompt(
        &mut self,
        tab: TabId,
        outcome: PermissionOutcome,
        open_system_settings: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_state) = self.tab_mut(tab) else {
            return;
        };
        if tab_state.permission_prompts.is_empty() {
            return;
        }
        let pending = tab_state.permission_prompts.remove(0);
        if let Some(engine) = &self.engine {
            engine.answer_permission_prompt(
                tab,
                pending.prompt.request,
                outcome,
                pending.device.as_deref(),
                open_system_settings,
            );
        }
        self.permission_prompt_shown(tab, cx);
        cx.notify();
    }

    fn choose_permission_device(
        &mut self,
        tab: TabId,
        request: u64,
        device: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(pending) = self.shown_permission_prompt(tab, request) {
            pending.device = Some(device);
        }
        cx.notify();
    }

    pub(in crate::browser) fn render_permission_prompt(
        &self,
        theme: Theme,
        _: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.active_tab()?;
        let pending = tab.permission_prompts.first()?;
        let tab_id = tab.id;
        let prompt = &pending.prompt;
        let request = prompt.request;
        let takes_clicks = pending.takes_clicks;
        let feature = feature_text(prompt.permission);
        let origin = self.page_state.borrow().origin()?;

        let title: SharedString = if prompt.system_denied_notice {
            format!("Lazybird can't {feature}").into()
        } else {
            format!("{} wants to {feature}", prompt.requester).into()
        };
        let mut body: Vec<AnyElement> = Vec::new();
        if prompt.system_denied_notice {
            body.push(
                div()
                    .text_color(theme.muted_text)
                    .whitespace_normal()
                    .child(format!(
                        "Your system's privacy settings don't let Lazybird {feature}."
                    ))
                    .into_any_element(),
            );
        } else if prompt.show_os_hint {
            body.push(
                div()
                    .text_color(theme.muted_text)
                    .whitespace_normal()
                    .child(format!(
                        "Your system will then ask you to let Lazybird {feature}."
                    ))
                    .into_any_element(),
            );
        }
        if !prompt.system_denied_notice && prompt.devices.len() > 1 {
            let devices = prompt.devices.iter().enumerate().map(|(index, device)| {
                let selected = pending.device.as_deref() == Some(device.id.as_str());
                let id = device.id.clone();
                let label: SharedString = if device.label.is_empty() {
                    "Unnamed device".into()
                } else {
                    device.label.clone().into()
                };
                div()
                    .id(("permission-device", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .hover(|this| this.bg(theme.hover))
                    .when(selected, |this| this.bg(theme.selection))
                    .child(div().w(px(14.)).flex_none().when(selected, |this| {
                        this.child(Icon::new(IconName::Check).size(px(14.)))
                    }))
                    .child(div().truncate().child(label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.choose_permission_device(tab_id, request, id.clone(), cx)
                    }))
            });
            body.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .children(devices)
                    .into_any_element(),
            );
        }

        let button = |id: &'static str, label: &'static str, primary: bool| {
            let button = Button::new(id)
                .debug_selector(move || id.into())
                .label(label)
                .disabled(!takes_clicks)
                .w_full();
            if primary {
                button.primary()
            } else {
                button.ghost()
            }
        };
        let mut buttons: Vec<AnyElement> = Vec::new();
        if prompt.system_denied_notice {
            buttons.push(
                button("permission-settings", "Open Settings", true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.click_permission_prompt(
                            tab_id,
                            request,
                            PermissionOutcome::Dismissed,
                            true,
                            cx,
                        )
                    }))
                    .into_any_element(),
            );
            buttons.push(
                button("permission-not-now", "Not now", false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.click_permission_prompt(
                            tab_id,
                            request,
                            PermissionOutcome::Dismissed,
                            false,
                            cx,
                        )
                    }))
                    .into_any_element(),
            );
        } else {
            // A notification grant has no one-time form. A one-time grant would end just when the site wants to send a
            // notification.
            let one_time = prompt.permission != Permission::Notifications;
            buttons.push(
                button(
                    "permission-allow",
                    if one_time {
                        "Allow while visiting the site"
                    } else {
                        "Allow"
                    },
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.click_permission_prompt(
                        tab_id,
                        request,
                        PermissionOutcome::AllowAlways,
                        false,
                        cx,
                    )
                }))
                .into_any_element(),
            );
            if one_time {
                buttons.push(
                    button("permission-allow-once", "Allow this time", false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.click_permission_prompt(
                                tab_id,
                                request,
                                PermissionOutcome::AllowOnce,
                                false,
                                cx,
                            )
                        }))
                        .into_any_element(),
                );
            }
            buttons.push(
                button("permission-block", "Never allow", false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.click_permission_prompt(
                            tab_id,
                            request,
                            PermissionOutcome::Block,
                            false,
                            cx,
                        )
                    }))
                    .into_any_element(),
            );
        }

        let card = div()
            // A press on one request and a release on the next is no click, since their buttons have different IDs.
            .id(("permission-prompt", request))
            .debug_selector(|| "permission-prompt".into())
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
                            .text_color(theme.accent)
                            .child(Icon::new(feature_icon(prompt.permission)).size(px(18.))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pt(px(6.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(title),
                    )
                    .child(
                        div()
                            .id("permission-close")
                            .flex_none()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .text_color(theme.muted_text)
                            .hover(|this| this.bg(theme.hover))
                            .child(Icon::new(IconName::X).size(px(14.)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.click_permission_prompt(
                                    tab_id,
                                    request,
                                    PermissionOutcome::Dismissed,
                                    false,
                                    cx,
                                )
                            })),
                    ),
            )
            .children(body)
            .child(div().flex().flex_col().gap_1().children(buttons));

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
