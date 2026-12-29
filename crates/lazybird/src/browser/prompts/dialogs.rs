//! Each dialog belongs to its tab, and shows only while its tab shows. The file picker is the open dialog of the system.

use std::pin::pin;

use futures::{
    channel::oneshot,
    future::{Either, select},
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, MouseButton, Rgba,
    SharedString, Subscription, Window, anchored, deferred, div, point, prelude::*, px,
};
use gpui_component::{
    Disableable as _,
    button::{Button, ButtonVariants as _},
    calendar::{Calendar, CalendarEvent, CalendarState, Date, Matcher},
    input::{self, Input, InputEvent, InputState},
};
use jiff::civil;

use super::click_delay::ClickDelay;
use crate::browser::{Browser, dialog_focus::move_focus_on_tab};
use crate::{
    engine::{
        AuthenticationRequest, DatePickerRequest, Dialog, DialogKind, DialogSpeaker,
        ExternalUrlRequest, PageQuestion, TabId,
    },
    theme::Theme,
};

const SWATCHES: [u32; 24] = [
    0x000000, 0x434343, 0x7f7f7f, 0xb7b7b7, 0xd9d9d9, 0xffffff, 0xe6194b, 0xf58231, 0xffe119,
    0xbfef45, 0x3cb44b, 0x42d4f4, 0x4363d8, 0x911eb4, 0xf032e6, 0xfabed4, 0xffd8b1, 0xfffac8,
    0xaaffc3, 0xdcbeff, 0x800000, 0x9a6324, 0x469990, 0x000075,
];

pub(in crate::browser) enum PageDialog {
    Message {
        kind: DialogKind,
        speaker: DialogSpeaker,
        message: SharedString,
        /// `Some` only for a prompt.
        input: Option<Entity<InputState>>,
        focus: FocusHandle,
        _subscription: Option<Subscription>,
    },
    Date {
        input_type: String,
        calendar: Option<Entity<CalendarState>>,
        /// `Some` only for a time or datetime-local input.
        time: Option<Entity<InputState>>,
        error: Option<SharedString>,
        focus: FocusHandle,
        _subscriptions: Vec<Subscription>,
    },
    Color {
        picker: u64,
        initial: Rgba,
        current: Rgba,
        hex: Entity<InputState>,
        focus: FocusHandle,
        _subscription: Subscription,
    },

    ExternalUrl {
        request: u64,
        url: SharedString,
        initiator: Option<SharedString>,
        application: Option<SharedString>,
        focus: FocusHandle,
        click_delay: ClickDelay,
    },
    Authentication {
        request: u64,
        origin: SharedString,
        message: SharedString,
        username: Entity<InputState>,
        password: Entity<InputState>,
        focus: FocusHandle,
        _subscriptions: Vec<Subscription>,
    },
}

impl PageDialog {
    fn focus_target(&self, cx: &App) -> FocusHandle {
        match self {
            PageDialog::Message {
                input: Some(input), ..
            } => input.focus_handle(cx),
            PageDialog::Date {
                calendar: None,
                time: Some(time),
                ..
            } => time.focus_handle(cx),
            PageDialog::Authentication { username, .. } => username.focus_handle(cx),
            PageDialog::Message { focus, .. }
            | PageDialog::Date { focus, .. }
            | PageDialog::Color { focus, .. }
            | PageDialog::ExternalUrl { focus, .. } => focus.clone(),
        }
    }

    fn fields(&self) -> Vec<Entity<InputState>> {
        match self {
            PageDialog::Message { input, .. } => input.iter().cloned().collect(),
            PageDialog::Date { time, .. } => time.iter().cloned().collect(),
            PageDialog::Color { hex, .. } => vec![hex.clone()],
            PageDialog::Authentication {
                username, password, ..
            } => vec![username.clone(), password.clone()],
            PageDialog::ExternalUrl { .. } => Vec::new(),
        }
    }
}

impl Browser {
    pub(in crate::browser) fn show_dialog(
        &mut self,
        tab: TabId,
        dialog: Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // As in Ladybird's UI, the page cannot ask while the user is asked to sign in, except whether to leave it.
        let request = match self.dialog_slot(tab).and_then(|dialog| dialog.as_ref()) {
            Some(PageDialog::Authentication { request, .. }) => Some(*request),
            _ => None,
        };
        if let (Some(request), Some(engine)) = (request, &self.engine) {
            if dialog.kind == DialogKind::BeforeUnload {
                engine.answer_authentication(tab, request, None);
            } else {
                engine.dialog_closed(tab, false, None);
                return;
            }
        }
        let input = (dialog.kind == DialogKind::Prompt).then(|| {
            cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_value(dialog.default_text.clone(), window, cx);
                input
            })
        });
        let subscription = input.as_ref().map(|input| {
            cx.subscribe_in(
                input,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.close_page_dialog(tab, true, window, cx);
                    }
                },
            )
        });
        // Select the default text of the page, so that the user's typing replaces it.
        if let Some(input) = &input {
            input.update(cx, |input, cx| input.select_all(window, cx));
        }
        let message = if dialog.kind == DialogKind::BeforeUnload {
            "This page is asking you to confirm that you want to leave. Information you've entered may not be saved."
                .into()
        } else {
            dialog.message.into()
        };
        self.set_page_dialog(
            tab,
            PageDialog::Message {
                kind: dialog.kind,
                speaker: dialog.speaker,
                message,
                input,
                focus: cx.focus_handle(),
                _subscription: subscription,
            },
            window,
            cx,
        );
    }

    pub(in crate::browser) fn show_external_url_confirmation(
        &mut self,
        tab: TabId,
        request: ExternalUrlRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ExternalUrlRequest {
            request,
            url,
            initiator,
            application,
        } = request;
        // As in Ladybird's UI, a dialog that the page already shows has priority. So the engine gets a refusal for the
        // link.
        let busy = self
            .tabs
            .iter()
            .find(|candidate| candidate.id == tab)
            .is_none_or(|tab| tab.dialog.is_some());
        if busy {
            if let Some(engine) = &self.engine {
                engine.answer_external_url(tab, request, false);
            }
            return;
        }
        self.set_page_dialog(
            tab,
            PageDialog::ExternalUrl {
                request,
                url: url.into(),
                initiator: initiator.map(Into::into),
                application: application.map(Into::into),
                focus: cx.focus_handle(),
                click_delay: ClickDelay::start(cx),
            },
            window,
            cx,
        );
    }

    /// The question whether to open another application shows again, with the tab.
    pub(in crate::browser) fn external_url_confirmation_shown(
        &mut self,
        tab: TabId,
        cx: &mut Context<Self>,
    ) {
        if let Some(Some(PageDialog::ExternalUrl { click_delay, .. })) = self.dialog_slot(tab) {
            *click_delay = ClickDelay::start(cx);
        }
    }

    fn click_open_external_url(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Some(PageDialog::ExternalUrl { click_delay, .. })) = self.dialog_slot(tab)
            && click_delay.is_over()
        {
            self.close_page_dialog(tab, true, window, cx);
        }
    }

    pub(in crate::browser) fn show_authentication(
        &mut self,
        tab: TabId,
        request: AuthenticationRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The request waits for the dialog that the page shows to close.
        if self.dialog_slot(tab).is_some_and(|dialog| dialog.is_some()) {
            if let Some(tab) = self.tab_mut(tab) {
                tab.waiting_authentication = Some(request);
            } else if let Some(engine) = &self.engine {
                engine.answer_authentication(tab, request.request, None);
            }
            return;
        }
        let AuthenticationRequest {
            request,
            origin,
            other_site,
            not_private,
        } = request;
        let mut message = if other_site {
            "Another site than the one in this tab is asking you to sign in.".to_owned()
        } else {
            "This site is asking you to sign in.".to_owned()
        };
        if not_private {
            message.push_str(" Your connection to it is not private.");
        }
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("Username"));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Password")
        });
        let subscriptions = [&username, &password]
            .map(|input| {
                cx.subscribe_in(
                    input,
                    window,
                    move |this, _, event: &InputEvent, window, cx| {
                        if let InputEvent::PressEnter { .. } = event {
                            this.close_page_dialog(tab, true, window, cx);
                        }
                    },
                )
            })
            .into();
        self.set_page_dialog(
            tab,
            PageDialog::Authentication {
                request,
                origin: origin.into(),
                message: message.into(),
                username,
                password,
                focus: cx.focus_handle(),
                _subscriptions: subscriptions,
            },
            window,
            cx,
        );
    }

    pub(in crate::browser) fn cancel_authentication(
        &mut self,
        tab: TabId,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(waiting) = self.tab_mut(tab).map(|tab| &mut tab.waiting_authentication)
            && waiting
                .as_ref()
                .is_some_and(|waiting| waiting.request == request)
        {
            *waiting = None;
        }
        let Some(slot) = self.dialog_slot(tab) else {
            return;
        };
        if !matches!(slot, Some(PageDialog::Authentication { request: shown, .. }) if *shown == request)
        {
            return;
        }
        *slot = None;
        self.page_dialog_closed(tab, window, cx);
        cx.notify();
    }

    pub(in crate::browser) fn show_file_picker(
        &mut self,
        tab: TabId,
        allow_multiple: bool,
        accept: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let (picker, withdrawn) = oneshot::channel();
        self.file_pickers.insert(tab, picker);
        // AppKit runs the events of the app while the panel shows. So the panel opens from its own task, outside of any
        // update.
        cx.spawn_in(window, async move |this, cx| {
            let paths = {
                let choice = pin!(crate::open_panel::choose_files(
                    allow_multiple,
                    accept,
                    "Choose",
                    cx
                ));
                match select(choice, withdrawn).await {
                    Either::Left((paths, _)) => paths,
                    Either::Right(_) => return,
                }
            };
            engine.file_picker_closed(tab, &paths);
            this.update(cx, |this, _| this.file_pickers.remove(&tab))
                .ok();
        })
        .detach();
    }

    pub(in crate::browser) fn withdraw_page_question(
        &mut self,
        tab: TabId,
        question: PageQuestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if question == PageQuestion::FilePicker {
            self.file_pickers.remove(&tab);
            return;
        }
        let withdrawn = self.dialog_slot(tab).and_then(|slot| {
            slot.take_if(|dialog| match question {
                PageQuestion::Dialog => matches!(dialog, PageDialog::Message { .. }),
                PageQuestion::DatePicker => matches!(dialog, PageDialog::Date { .. }),
                PageQuestion::ColorPicker => matches!(dialog, PageDialog::Color { .. }),
                PageQuestion::FilePicker => false,
            })
        });
        if withdrawn.is_some() {
            self.page_dialog_closed(tab, window, cx);
            cx.notify();
        }
    }

    pub(in crate::browser) fn show_date_picker(
        &mut self,
        tab: TabId,
        request: DatePickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input_type = request.input_type.clone();
        let picks_date = input_type != "time";
        let picks_time = input_type == "time" || input_type == "datetime-local";

        let calendar = picks_date.then(|| {
            let date = parse_date(&input_type, &request.value);
            let minimum = parse_date(&input_type, &request.minimum);
            let maximum = parse_date(&input_type, &request.maximum);
            cx.new(|cx| {
                let mut calendar = CalendarState::new(window, cx);
                if minimum.is_some() || maximum.is_some() {
                    calendar = calendar.disabled_matcher(Matcher::Custom(Box::new(move |date| {
                        minimum.is_some_and(|minimum| *date < minimum)
                            || maximum.is_some_and(|maximum| *date > maximum)
                    })));
                }
                if let Some(date) = date {
                    calendar.set_date(Date::Single(Some(date)), window, cx);
                }
                calendar
            })
        });
        let time = picks_time.then(|| {
            let current = if input_type == "datetime-local" {
                request.value.get(11..).unwrap_or_default().to_owned()
            } else {
                request.value.clone()
            };
            cx.new(|cx| {
                let mut time = InputState::new(window, cx).placeholder("HH:MM");
                time.set_value(current, window, cx);
                time
            })
        });

        let mut subscriptions = Vec::new();
        if let Some(calendar) = &calendar {
            // When the input has no time, a click on a day picks the date.
            subscriptions.push(cx.subscribe_in(
                calendar,
                window,
                move |this, _, event: &CalendarEvent, window, cx| {
                    let CalendarEvent::Selected(_) = event;
                    if !picks_time {
                        this.close_page_dialog(tab, true, window, cx);
                    }
                },
            ));
        }
        if let Some(time) = &time {
            subscriptions.push(cx.subscribe_in(
                time,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.close_page_dialog(tab, true, window, cx);
                    }
                },
            ));
        }
        self.set_page_dialog(
            tab,
            PageDialog::Date {
                input_type,
                calendar,
                time,
                error: None,
                focus: cx.focus_handle(),
                _subscriptions: subscriptions,
            },
            window,
            cx,
        );
    }

    pub(in crate::browser) fn show_color_picker(
        &mut self,
        tab: TabId,
        picker: u64,
        color: Rgba,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hex = cx.new(|cx| {
            let mut hex = InputState::new(window, cx).placeholder("#rrggbb");
            hex.set_value(hex_of(color), window, cx);
            hex
        });
        let subscription = cx.subscribe_in(
            &hex,
            window,
            move |this, hex, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if let Some(color) = parse_hex(&hex.read(cx).value()) {
                        this.preview_color(tab, color, cx);
                    }
                }
                InputEvent::PressEnter { .. } => this.close_page_dialog(tab, true, window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        self.set_page_dialog(
            tab,
            PageDialog::Color {
                picker,
                initial: color,
                current: color,
                hex,
                focus: cx.focus_handle(),
                _subscription: subscription,
            },
            window,
            cx,
        );
    }

    /// When `tab` is the page of the extension popup, the dialog goes over the popup.
    fn dialog_slot(&mut self, tab: TabId) -> Option<&mut Option<PageDialog>> {
        if self.extension_popup_tab() == Some(tab) {
            return Some(&mut self.extension_buttons.popup_dialog);
        }
        if self.has_extension_sidebar(tab) {
            return self
                .extension_sidebar_mut(tab)
                .map(|sidebar| &mut sidebar.dialog);
        }
        self.tab_mut(tab).map(|tab| &mut tab.dialog)
    }

    fn set_page_dialog(
        &mut self,
        tab: TabId,
        dialog: PageDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_shown = self.active_tab == Some(tab)
            || self.extension_popup_tab() == Some(tab)
            || self.shown_extension_sidebar_tab() == Some(tab);
        let focus = dialog.focus_target(cx);
        let Some(slot) = self.dialog_slot(tab) else {
            return;
        };
        *slot = Some(dialog);
        if is_shown {
            self.close_page_popup(cx);
            self.close_tab_view(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Returns false when the active tab has no dialog.
    pub(in crate::browser) fn focus_page_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(focus) = self
            .active_tab()
            .and_then(|tab| tab.dialog.as_ref())
            .map(|dialog| dialog.focus_target(cx))
        else {
            return false;
        };
        window.focus(&focus, cx);
        true
    }

    fn preview_color(&mut self, tab: TabId, color: Rgba, cx: &mut Context<Self>) {
        let Some(PageDialog::Color {
            picker, current, ..
        }) = self.dialog_slot(tab).and_then(|dialog| dialog.as_mut())
        else {
            return;
        };
        *current = color;
        let picker = *picker;
        if let Some(engine) = &self.engine {
            engine.color_picker_update(tab, picker, Some(color), false);
        }
        cx.notify();
    }

    fn pick_swatch(
        &mut self,
        tab: TabId,
        color: Rgba,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(PageDialog::Color { hex, .. }) =
            self.dialog_slot(tab).and_then(|dialog| dialog.as_ref())
        {
            let hex = hex.clone();
            hex.update(cx, |hex, cx| hex.set_value(hex_of(color), window, cx));
        }
        self.preview_color(tab, color, cx);
    }

    /// This also gives the answer to the page.
    pub(in crate::browser) fn close_page_dialog(
        &mut self,
        tab: TabId,
        accepted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let Some(dialog) = self.dialog_slot(tab).and_then(Option::take) else {
            return;
        };
        match &dialog {
            PageDialog::Message { input, .. } => {
                let text = input
                    .as_ref()
                    .filter(|_| accepted)
                    .map(|input| input.read(cx).value().to_string());
                engine.dialog_closed(tab, accepted, text.as_deref());
            }
            PageDialog::Date {
                input_type,
                calendar,
                time,
                ..
            } => {
                let value = if accepted {
                    match picked_value(input_type, calendar.as_ref(), time.as_ref(), cx) {
                        Ok(value) => Some(value),
                        Err(error) => {
                            // The dialog stays open until the user picks a value that the input accepts, or cancels.
                            let mut dialog = dialog;
                            if let PageDialog::Date { error: slot, .. } = &mut dialog {
                                *slot = Some(error.into());
                            }
                            if let Some(slot) = self.dialog_slot(tab) {
                                *slot = Some(dialog);
                            }
                            cx.notify();
                            return;
                        }
                    }
                } else {
                    None
                };
                engine.date_picker_closed(tab, value.as_deref());
            }
            PageDialog::Color {
                picker,
                initial,
                current,
                ..
            } => {
                engine.color_picker_update(
                    tab,
                    *picker,
                    Some(if accepted { *current } else { *initial }),
                    true,
                );
            }
            PageDialog::ExternalUrl { request, .. } => {
                engine.answer_external_url(tab, *request, accepted);
            }
            PageDialog::Authentication {
                request,
                username,
                password,
                ..
            } => {
                let credentials = accepted.then(|| {
                    (
                        username.read(cx).value().to_string(),
                        password.read(cx).value().to_string(),
                    )
                });
                engine.answer_authentication(tab, *request, credentials);
            }
        }
        self.page_dialog_closed(tab, window, cx);
        cx.notify();
    }

    /// The page that asked is gone, so only the engine's own question gets an answer. A request to sign in stays: it comes
    /// from the network, not from the page.
    pub(in crate::browser) fn drop_dialog_of_crashed_page(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.dialog_slot(tab).and_then(|slot| {
            slot.take_if(|dialog| !matches!(dialog, PageDialog::Authentication { .. }))
        }) else {
            return;
        };
        if let (PageDialog::ExternalUrl { request, .. }, Some(engine)) = (&dialog, &self.engine) {
            engine.answer_external_url(tab, *request, false);
        }
        self.page_dialog_closed(tab, window, cx);
    }

    /// Shows the request to sign in that waited for the dialog, if there is one.
    fn page_dialog_closed(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(request) = self
            .tab_mut(tab)
            .and_then(|tab| tab.waiting_authentication.take())
        {
            self.show_authentication(tab, request, window, cx);
        } else if self.extension_popup_tab() == Some(tab) {
            if let Some(focus) = self.extension_popup_focus(cx) {
                window.focus(&focus, cx);
            }
        } else if self.shown_extension_sidebar_tab() == Some(tab) {
            if let Some(focus) = self.extension_sidebar_focus() {
                window.focus(&focus, cx);
            }
        } else if self.active_tab == Some(tab) {
            window.focus(&self.page_focus, cx);
        }
    }

    pub(in crate::browser) fn render_page_dialog(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.active_tab()?;
        let dialog = tab.dialog.as_ref()?;
        Some(
            div()
                .id("page-dialog-scrim")
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(48.))
                .bg(gpui::black().opacity(if theme.is_dark { 0.4 } else { 0.15 }))
                .occlude()
                .child(self.render_dialog_card(tab.id, &tab.address.host, dialog, theme, cx))
                .into_any_element(),
        )
    }

    pub(in crate::browser) fn render_extension_sidebar_dialog(
        &self,
        tab: TabId,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sidebar = self
            .extension_sidebars
            .sidebars
            .iter()
            .find(|sidebar| sidebar.tab == tab)?;
        let dialog = sidebar.dialog.as_ref()?;
        Some(
            div()
                .id("extension-sidebar-dialog-scrim")
                .debug_selector(|| "extension-sidebar-dialog-scrim".into())
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(24.))
                .px_2()
                .bg(gpui::black().opacity(if theme.is_dark { 0.4 } else { 0.15 }))
                .occlude()
                .child(self.render_dialog_card(tab, &sidebar.name, dialog, theme, cx))
                .into_any_element(),
        )
    }

    pub(in crate::browser) fn render_extension_popup_dialog(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.extension_popup_tab()?;
        let dialog = self.extension_buttons.popup_dialog.as_ref()?;
        let origin = self.extension_popup_origin()?;
        let name = self.extension_popup_name().unwrap_or_default();
        Some(
            deferred(
                anchored()
                    .position(origin + point(px(8.), px(8.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(self.render_dialog_card(tab, &name, dialog, theme, cx)),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    /// `page_name` is the page's host or the extension's name.
    fn render_dialog_card(
        &self,
        tab_id: TabId,
        page_name: &str,
        dialog: &PageDialog,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, body, buttons): (Option<SharedString>, AnyElement, Vec<AnyElement>) =
            match dialog {
                PageDialog::Message {
                    kind,
                    speaker,
                    message,
                    input,
                    ..
                } => {
                    let title = message_title(*kind, speaker, page_name);
                    let body = div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().whitespace_normal().child(message.clone()))
                        .when_some(input.clone(), |this, input| {
                            this.child(Input::new(&input).h(px(30.)))
                        })
                        .into_any_element();
                    let mut buttons = Vec::new();
                    let (cancel, accept) = match kind {
                        DialogKind::Alert => (None, "OK"),
                        DialogKind::Confirm | DialogKind::Prompt => (Some("Cancel"), "OK"),
                        DialogKind::BeforeUnload => (Some("Stay"), "Leave"),
                    };
                    if let Some(cancel) = cancel {
                        buttons.push(
                            Button::new("dialog-cancel")
                                .debug_selector(|| "dialog-cancel".into())
                                .label(cancel)
                                .ghost()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.close_page_dialog(tab_id, false, window, cx)
                                }))
                                .into_any_element(),
                        );
                    }
                    buttons.push(
                        Button::new("dialog-accept")
                            .debug_selector(|| "dialog-accept".into())
                            .label(accept)
                            .primary()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_page_dialog(tab_id, true, window, cx)
                            }))
                            .into_any_element(),
                    );
                    (Some(title), body, buttons)
                }
                PageDialog::Date {
                    input_type,
                    calendar,
                    time,
                    error,
                    ..
                } => {
                    let title = match input_type.as_str() {
                        "time" => "Choose a Time",
                        "month" => "Choose a Month",
                        "week" => "Choose a Week",
                        "datetime-local" => "Choose a Date and Time",
                        _ => "Choose a Date",
                    };
                    let body = div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .when_some(calendar.clone(), |this, calendar| {
                            this.child(
                                div()
                                    .debug_selector(|| "date-calendar".into())
                                    .child(Calendar::new(&calendar)),
                            )
                        })
                        .when_some(time.clone(), |this, time| {
                            this.child(div().w_full().child(Input::new(&time).h(px(30.))))
                        })
                        .when_some(error.clone(), |this, error| {
                            this.child(
                                div()
                                    .debug_selector(|| "date-error".into())
                                    .text_size(px(12.))
                                    .text_color(theme.warning)
                                    .child(error),
                            )
                        })
                        .into_any_element();
                    let mut buttons = vec![
                        Button::new("date-clear")
                            .debug_selector(|| "date-clear".into())
                            .label("Clear")
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                // An empty value tells the engine to clear the input.
                                if let Some(engine) = &this.engine {
                                    engine.date_picker_closed(tab_id, Some(""));
                                }
                                if let Some(slot) = this.dialog_slot(tab_id) {
                                    *slot = None;
                                }
                                this.page_dialog_closed(tab_id, window, cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                        Button::new("date-cancel")
                            .debug_selector(|| "date-cancel".into())
                            .label("Cancel")
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_page_dialog(tab_id, false, window, cx)
                            }))
                            .into_any_element(),
                    ];
                    if time.is_some() {
                        buttons.push(
                            Button::new("date-accept")
                                .debug_selector(|| "date-accept".into())
                                .label("OK")
                                .primary()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.close_page_dialog(tab_id, true, window, cx)
                                }))
                                .into_any_element(),
                        );
                    }
                    (Some(title.into()), body, buttons)
                }
                PageDialog::Color { current, hex, .. } => {
                    let current = *current;
                    let body = div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(div().flex().flex_wrap().gap_1p5().children(
                            SWATCHES.iter().enumerate().map(|(index, swatch)| {
                                let color: Rgba = gpui::rgb(*swatch);
                                let is_current = hex_of(color) == hex_of(current);
                                div()
                                    .id(("swatch", index))
                                    .debug_selector(move || format!("swatch-{index}"))
                                    .size(px(28.))
                                    .rounded_md()
                                    .bg(color)
                                    .border_2()
                                    .border_color(if is_current {
                                        theme.accent
                                    } else {
                                        theme.border
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.pick_swatch(tab_id, color, window, cx)
                                    }))
                            }),
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .size(px(30.))
                                        .flex_none()
                                        .rounded_md()
                                        .bg(current)
                                        .border_1()
                                        .border_color(theme.border),
                                )
                                .child(
                                    div()
                                        .debug_selector(|| "color-hex".into())
                                        .flex_1()
                                        .child(Input::new(hex).h(px(30.))),
                                ),
                        )
                        .into_any_element();
                    let buttons = vec![
                        Button::new("color-cancel")
                            .debug_selector(|| "color-cancel".into())
                            .label("Cancel")
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_page_dialog(tab_id, false, window, cx)
                            }))
                            .into_any_element(),
                        Button::new("color-accept")
                            .debug_selector(|| "color-accept".into())
                            .label("OK")
                            .primary()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_page_dialog(tab_id, true, window, cx)
                            }))
                            .into_any_element(),
                    ];
                    (Some("Choose a Color".into()), body, buttons)
                }
                PageDialog::ExternalUrl {
                    url,
                    initiator,
                    application,
                    click_delay,
                    ..
                } => {
                    let scheme = url.split(':').next().unwrap_or_default().to_owned();
                    let who = initiator.clone().unwrap_or_else(|| "This page".into());
                    let (title, with, open): (SharedString, SharedString, SharedString) =
                        match application {
                            Some(application) => (
                                format!("Open {application}?").into(),
                                application.clone(),
                                format!("Open {application}").into(),
                            ),
                            None => (
                                "Open another application?".into(),
                                "another application".into(),
                                "Open".into(),
                            ),
                        };
                    let body = div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .whitespace_normal()
                                .child(format!("{who} wants to open a {scheme} link with {with}.")),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_text)
                                .whitespace_normal()
                                .child(url.clone()),
                        )
                        .into_any_element();
                    let buttons = vec![
                        Button::new("external-url-cancel")
                            .debug_selector(|| "external-url-cancel".into())
                            .label("Cancel")
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_page_dialog(tab_id, false, window, cx)
                            }))
                            .into_any_element(),
                        Button::new("external-url-open")
                            .debug_selector(|| "external-url-open".into())
                            .label(open)
                            .primary()
                            .disabled(!click_delay.is_over())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.click_open_external_url(tab_id, window, cx)
                            }))
                            .into_any_element(),
                    ];
                    (Some(title), body, buttons)
                }
                PageDialog::Authentication {
                    origin,
                    message,
                    username,
                    password,
                    ..
                } => {
                    let body = div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().whitespace_normal().child(message.clone()))
                        .child(
                            div()
                                .debug_selector(|| "authentication-username".into())
                                .child(Input::new(username).h(px(30.))),
                        )
                        .child(
                            div()
                                .debug_selector(|| "authentication-password".into())
                                .child(Input::new(password).h(px(30.))),
                        )
                        .into_any_element();
                    let buttons = vec![
                        Button::new("authentication-cancel")
                            .debug_selector(|| "authentication-cancel".into())
                            .label("Cancel")
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_page_dialog(tab_id, false, window, cx)
                            }))
                            .into_any_element(),
                        Button::new("authentication-sign-in")
                            .debug_selector(|| "authentication-sign-in".into())
                            .label("Sign In")
                            .primary()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_page_dialog(tab_id, true, window, cx)
                            }))
                            .into_any_element(),
                    ];
                    (Some(origin.clone()), body, buttons)
                }
            };
        // The keyboard does not accept a request to open another application: Enter does not, and Tab does not go to the
        // button. Key presses that the user meant for the page could otherwise open it.
        let keyboard_accepts = !matches!(dialog, PageDialog::ExternalUrl { .. });
        let fields = dialog.fields();

        let focus = match dialog {
            PageDialog::Message { focus, .. }
            | PageDialog::Date { focus, .. }
            | PageDialog::Color { focus, .. }
            | PageDialog::ExternalUrl { focus, .. }
            | PageDialog::Authentication { focus, .. } => focus.clone(),
        };
        div()
            .id("page-dialog")
            .debug_selector(|| "page-dialog".into())
            .track_focus(&focus)
            .key_context("PageDialog")
            .w(px(380.))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .rounded_xl()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_2xl()
            .text_color(theme.text)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_action(cx.listener(move |this, _: &input::Escape, window, cx| {
                this.close_page_dialog(tab_id, false, window, cx)
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if keyboard_accepts && move_focus_on_tab(event, &focus, &fields, window, cx) {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => this.close_page_dialog(tab_id, false, window, cx),
                    // A button that has the keyboard prevents the default, and Enter presses it.
                    "enter" if keyboard_accepts && !window.default_prevented() => {
                        this.close_page_dialog(tab_id, true, window, cx)
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .when_some(title, |this, title| {
                let selector = format!("dialog-title: {title}");
                this.child(
                    div()
                        .debug_selector(move || selector)
                        .text_size(px(15.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
            })
            .child(body)
            .child(div().flex().justify_end().gap_2().children(buttons))
            .into_any_element()
    }
}

/// `page_name` is the page's host or the extension's name.
pub(in crate::browser) fn message_title(
    kind: DialogKind,
    speaker: &DialogSpeaker,
    page_name: &str,
) -> SharedString {
    match (kind, speaker) {
        (DialogKind::BeforeUnload, _) => "Leave this page?".into(),
        (_, DialogSpeaker::Frame(origin)) => format!("An embedded page at {origin} says").into(),
        (_, DialogSpeaker::OpaqueOrigin) => "This document says".into(),
        (_, DialogSpeaker::Page) if page_name.is_empty() => "This page says".into(),
        (_, DialogSpeaker::Page) => format!("{page_name} says").into(),
    }
}

/// `value` is in the format that an input of `input_type` uses.
fn parse_date(input_type: &str, value: &str) -> Option<civil::Date> {
    match input_type {
        "month" => format!("{value}-01").parse().ok(),
        "week" => {
            let (year, week) = value.split_once("-W")?;
            civil::ISOWeekDate::new(
                year.parse().ok()?,
                week.parse().ok()?,
                jiff::civil::Weekday::Monday,
            )
            .ok()
            .map(|week| week.date())
        }
        _ => value.get(..10)?.parse().ok(),
    }
}

/// The value is in the format that the input uses. An `Err` holds a message for the user.
fn picked_value(
    input_type: &str,
    calendar: Option<&Entity<CalendarState>>,
    time: Option<&Entity<InputState>>,
    cx: &App,
) -> Result<String, &'static str> {
    let date = calendar.map(|calendar| match calendar.read(cx).date() {
        Date::Single(date) => date,
        Date::Range(start, _) => start,
    });
    let date = match date {
        Some(Some(date)) => Some(date),
        Some(None) => return Err("Pick a day."),
        None => None,
    };
    let time = match time {
        Some(time) => match parse_time(&time.read(cx).value()) {
            Some(time) => Some(time),
            None => return Err("Enter a time such as 9:30, 14:05 or 2:05 pm."),
        },
        None => None,
    };
    let date = date.map(|date| match input_type {
        "month" => format!("{:04}-{:02}", date.year(), date.month()),
        "week" => {
            let week = date.iso_week_date();
            format!("{:04}-W{:02}", week.year(), week.week())
        }
        _ => format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day()),
    });
    Ok(match (date, time) {
        (Some(date), Some(time)) => format!("{date}T{time}"),
        (Some(date), None) => date,
        (None, Some(time)) => time,
        (None, None) => String::new(),
    })
}

/// The user can type a time such as `9:30`, `14:05:30`, or `2:05 pm`. The result is in the format of an input: `HH:MM`,
/// or `HH:MM:SS` with seconds.
fn parse_time(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    let (text, afternoon) = if let Some(rest) = text.strip_suffix("pm") {
        (rest.trim_end(), Some(true))
    } else if let Some(rest) = text.strip_suffix("am") {
        (rest.trim_end(), Some(false))
    } else {
        (text.as_str(), None)
    };
    let mut parts = text.split(':');
    let mut hour: u32 = parts.next()?.parse().ok()?;
    let minute = parts.next()?;
    let second = parts.next();
    if parts.next().is_some() || minute.len() != 2 {
        return None;
    }
    let minute: u32 = minute.parse().ok()?;
    let second: Option<u32> = match second {
        Some(second) if second.len() == 2 => Some(second.parse().ok()?),
        Some(_) => return None,
        None => None,
    };
    match afternoon {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(true) if hour != 12 => hour += 12,
        Some(false) if hour == 12 => hour = 0,
        _ => {}
    }
    if hour > 23 || minute > 59 || second.is_some_and(|second| second > 59) {
        return None;
    }
    Some(match second {
        Some(second) => format!("{hour:02}:{minute:02}:{second:02}"),
        None => format!("{hour:02}:{minute:02}"),
    })
}

fn hex_of(color: Rgba) -> String {
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(color.r),
        channel(color.g),
        channel(color.b)
    )
}

fn parse_hex(text: &str) -> Option<Rgba> {
    let hex = text.trim().trim_start_matches('#');
    let hex = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect(),
        6 => hex.to_owned(),
        _ => return None,
    };
    u32::from_str_radix(&hex, 16).ok().map(gpui::rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_dates_inputs_hold() {
        let date = |s: &str| s.parse::<civil::Date>().unwrap();
        assert_eq!(parse_date("date", "2026-12-17"), Some(date("2026-12-17")));
        assert_eq!(
            parse_date("datetime-local", "2026-12-17T09:30"),
            Some(date("2026-12-17"))
        );
        assert_eq!(parse_date("month", "2026-02"), Some(date("2026-02-01")));
        // The first ISO week of 2026 starts on Monday the 29th of December 2025.
        assert_eq!(parse_date("week", "2026-W01"), Some(date("2025-12-29")));
        assert_eq!(parse_date("date", ""), None);
    }

    #[test]
    fn reads_times_as_people_type_them() {
        assert_eq!(parse_time("9:30").as_deref(), Some("09:30"));
        assert_eq!(parse_time(" 14:05 ").as_deref(), Some("14:05"));
        assert_eq!(parse_time("14:05:30").as_deref(), Some("14:05:30"));
        assert_eq!(parse_time("2:05 pm").as_deref(), Some("14:05"));
        assert_eq!(parse_time("12:00am").as_deref(), Some("00:00"));
        assert_eq!(parse_time("12:15 PM").as_deref(), Some("12:15"));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("9:3"), None);
        assert_eq!(parse_time("13:00 pm"), None);
        assert_eq!(parse_time("930"), None);
    }

    #[test]
    fn colors_round_trip_through_hex() {
        assert_eq!(parse_hex("#ff8000").map(hex_of).as_deref(), Some("#ff8000"));
        assert_eq!(parse_hex("f80").map(hex_of).as_deref(), Some("#ff8800"));
        assert_eq!(parse_hex("#12"), None);
    }
}
