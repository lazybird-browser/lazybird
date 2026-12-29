//! Connects this machine to a Lazybird Sync server, and shows how the sync goes.

use std::time::Duration;

use gpui::{
    AnyElement, App, ClipboardItem, ClipboardKind, Context, Entity, FocusHandle, Focusable as _,
    KeyDownEvent, MouseButton, SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use gpui_base::{SelectableText, TextSelection, TextSelectionLayer};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, IconName,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    scroll::{Scrollbar, ScrollbarMode},
};

use super::{Browser, Copy, ShowSync};
use crate::{
    sync::{SyncClient, SyncState},
    theme::Theme,
};

const COPIED_TIME: Duration = Duration::from_secs(3);

/// What the dialog asks the user to confirm.
#[derive(Clone, Copy, PartialEq)]
enum Question {
    Disconnect,
    Delete,
}

pub(super) struct SyncDialog {
    address: Entity<InputState>,
    machine_name: Entity<InputState>,
    /// Has the keyboard while the dialog has no field.
    focus: FocusHandle,
    question: Option<Question>,
    /// The button says that the code was copied until this ends.
    copied: Option<Task<()>>,
    scroll: gpui::ScrollHandle,
    _subscriptions: [Subscription; 2],
}

pub(super) fn needs_code(cx: &App) -> bool {
    SyncClient::code(cx).is_none() || *SyncClient::state(cx) == SyncState::NeedsCode
}

fn status(cx: &App) -> SharedString {
    match SyncClient::time_since_sync(cx) {
        Some(time) => format!("Last synced {}", ago(time)).into(),
        None if *SyncClient::state(cx) == SyncState::Busy => "Syncing…".into(),
        None => "Not synced yet".into(),
    }
}

fn ago(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    let (count, unit) = match minutes {
        0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

/// The time of the last sync or a warning, for the item of the browser menu.
pub(super) fn sync_menu_status(theme: Theme, cx: &App) -> AnyElement {
    if SyncClient::has_problem(cx) {
        return div()
            .debug_selector(|| "sync-menu-problem".into())
            .text_color(cx.theme().danger)
            .child(Icon::new(IconName::CircleX).size(px(14.)))
            .into_any_element();
    }
    let Some(time) = SyncClient::time_since_sync(cx).map(ago) else {
        return gpui::Empty.into_any_element();
    };
    div()
        .debug_selector({
            let time = time.clone();
            move || format!("sync-menu-time: {time}")
        })
        .italic()
        .text_size(px(12.))
        .text_color(theme.muted_text)
        .child(time)
        .into_any_element()
}

fn counted(count: usize, noun: &str) -> String {
    let digits = count.to_string();
    let mut number = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            number.push(',');
        }
        number.push(digit);
    }
    let plural = if count == 1 { "" } else { "s" };
    format!("{number} {noun}{plural}")
}

impl Browser {
    pub fn shows_sync(&self) -> bool {
        self.sync_dialog.is_some()
    }

    pub(super) fn show_sync(&mut self, _: &ShowSync, window: &mut Window, cx: &mut Context<Self>) {
        let address =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://sync.example.com"));
        let subscription =
            cx.subscribe_in(&address, window, |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.connect_sync(cx);
                }
            });
        let name = SyncClient::machine_name(cx).to_owned();
        let system_name = SyncClient::system_name(cx).to_owned();
        let machine_name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(name)
                .placeholder(system_name)
        });
        let name_subscription = cx.subscribe_in(
            &machine_name,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } | InputEvent::Blur = event {
                    this.save_machine_name(cx);
                }
            },
        );
        self.close_tab_view(cx);
        let focus = cx.focus_handle();
        if needs_code(cx) {
            window.focus(&address.focus_handle(cx), cx);
        } else {
            window.focus(&focus, cx);
        }
        self.sync_dialog = Some(SyncDialog {
            address,
            machine_name,
            focus,
            question: None,
            copied: None,
            scroll: gpui::ScrollHandle::new(),
            _subscriptions: [subscription, name_subscription],
        });
        SyncClient::dialog_opened(cx);
        cx.notify();
    }

    fn save_machine_name(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = &self.sync_dialog {
            let name = dialog.machine_name.read(cx).value().to_string();
            SyncClient::rename_machine(&name, cx);
        }
    }

    fn close_sync_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_machine_name(cx);
        if self.sync_dialog.take().is_some() {
            window.focus(&self.page_focus, cx);
            cx.notify();
        }
    }

    pub fn sync_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = &self.sync_dialog {
            // The fields come and go with the connection. Without this, the keyboard would stay with a field that no
            // longer shows, and Escape would not close the dialog.
            let address = dialog.address.focus_handle(cx);
            let machine_name = dialog.machine_name.focus_handle(cx);
            if needs_code(cx)
                && (dialog.focus.is_focused(window) || machine_name.is_focused(window))
            {
                window.focus(&address, cx);
            } else if !needs_code(cx) && address.is_focused(window) {
                window.focus(&dialog.focus, cx);
            }
        }
        self.synced_tabs_changed(window, cx);
        cx.notify();
    }

    fn disconnect_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_only_server_in_address(window, cx);
        SyncClient::disconnect(cx);
        self.ask_about_sync(None, window, cx);
    }

    fn delete_sync_data(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_only_server_in_address(window, cx);
        SyncClient::delete_data(cx);
        self.ask_about_sync(None, window, cx);
    }

    /// The field shows again without a connection. It must not show the sync code, which holds the secret key.
    fn keep_only_server_in_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server = SyncClient::code(cx).map(|code| code.server().to_owned());
        if let (Some(dialog), Some(server)) = (&mut self.sync_dialog, server) {
            dialog.copied = None;
            dialog
                .address
                .update(cx, |address, cx| address.set_value(server, window, cx));
        }
    }

    fn connect_sync(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.sync_dialog {
            // It was about the account before.
            dialog.question = None;
            let address = dialog.address.read(cx).value().to_string();
            SyncClient::connect(&address, cx);
        }
    }

    pub(super) fn render_sync_dialog(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.sync_dialog.as_ref()?;
        let (title, content, footer) = if needs_code(cx) {
            let (content, footer) = self.render_sync_form(dialog, theme, cx);
            ("Lazybird Sync", content, footer)
        } else if let Some(question) = dialog.question {
            let (content, footer) = match question {
                Question::Disconnect => self.render_sync_disconnection(dialog, theme, cx),
                Question::Delete => self.render_sync_deletion(theme, cx),
            };
            let title = match question {
                Question::Disconnect => "Disconnect from server",
                Question::Delete => "Delete sync data",
            };
            (title, content, footer)
        } else {
            let (content, footer) = self.render_sync_status(dialog, theme, cx);
            ("Lazybird Sync", content, footer)
        };
        Some(
            gpui::deferred(
                div()
                    .id("sync-dialog-scrim")
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(48.))
                    .pb(px(32.))
                    .bg(gpui::black().opacity(if theme.is_dark { 0.45 } else { 0.2 }))
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.close_sync_dialog(window, cx)),
                    )
                    .child(
                        div()
                            .id("sync-dialog")
                            .debug_selector(|| "sync-dialog".into())
                            .track_focus(&dialog.focus)
                            .w(px(560.))
                            .max_h_full()
                            .p_5()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .rounded_xl()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_2xl()
                            .text_color(theme.text)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_action(cx.listener(|_, _: &Copy, window, cx| {
                                let text = TextSelection::selected_text(window, cx);
                                if text.is_empty() {
                                    cx.propagate();
                                } else {
                                    cx.write_clipboard(
                                        ClipboardKind::Standard,
                                        ClipboardItem::new_string(text),
                                    );
                                }
                            }))
                            // It comes first, so that a button takes a press before it starts a selection.
                            .child(div().absolute().child(TextSelectionLayer))
                            .capture_key_down(cx.listener(
                                |this, event: &KeyDownEvent, window, cx| {
                                    if event.keystroke.key == "escape" {
                                        cx.stop_propagation();
                                        this.close_sync_dialog(window, cx);
                                    }
                                },
                            ))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(17.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(selectable(title)),
                            )
                            .child(
                                // A small window is lower than the dialog.
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .m(px(-4.))
                                    .mr(px(-16.))
                                    .child(
                                        div()
                                            .id("sync-dialog-body")
                                            .flex_1()
                                            .min_h_0()
                                            .track_scroll(&dialog.scroll)
                                            .overflow_y_scroll()
                                            // Room for the scrollbar, and for the ring around the focused field, which
                                            // the scrolling area cuts off.
                                            .p(px(4.))
                                            .pr(px(16.))
                                            .flex()
                                            .flex_col()
                                            .gap_3()
                                            .children(content),
                                    )
                                    .child(
                                        div().absolute().top_0().left_0().size_full().child(
                                            Scrollbar::vertical(&dialog.scroll)
                                                .mode(ScrollbarMode::Always),
                                        ),
                                    ),
                            )
                            .child(footer),
                    ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    fn render_sync_form(
        &self,
        dialog: &SyncDialog,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, AnyElement) {
        let busy = *SyncClient::state(cx) == SyncState::Busy;
        let error: Option<SharedString> = match SyncClient::state(cx) {
            SyncState::Failed(error) => Some(error.clone().into()),
            SyncState::NeedsCode => {
                Some("The data of this sync key was deleted. Paste a new sync key, or enter the URL of your server.".into())
            }
            _ => None,
        };
        let mut content = vec![
            introduction(theme, cx),
            div()
                .text_size(px(12.))
                .text_color(theme.muted_text)
                .child(selectable(
                    "Enter the URL of your server. If you have a sync key from another device, paste it here.",
                ))
                .into_any_element(),
            div()
                .debug_selector(|| "sync-address".into())
                .child(Input::new(&dialog.address).h(px(30.)))
                .into_any_element(),
        ];
        content.extend(error.map(|error| {
            div()
                .debug_selector(|| "sync-error".into())
                .text_size(px(12.))
                .text_color(theme.warning)
                .child(selectable(error))
                .into_any_element()
        }));
        let footer = buttons([
            button("sync-cancel")
                .debug_selector(|| "sync-cancel".into())
                .label("Cancel")
                .ghost()
                .on_click(cx.listener(|this, _, window, cx| this.close_sync_dialog(window, cx))),
            button("sync-connect")
                .debug_selector(|| "sync-connect".into())
                .label(if busy { "Connecting…" } else { "Connect" })
                .primary()
                .disabled(busy)
                .when(busy, |this| this.cursor_default())
                .on_click(cx.listener(|this, _, _, cx| this.connect_sync(cx))),
        ]);
        (content, footer)
    }

    fn render_sync_status(
        &self,
        dialog: &SyncDialog,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, AnyElement) {
        // After another failure, the server can still delete the data.
        let unreachable = SyncClient::server_is_unreachable(cx);
        let delete = button("sync-delete")
            .debug_selector(|| "sync-delete".into())
            .label("Delete sync data")
            .danger()
            .outline()
            .disabled(unreachable)
            .when(unreachable, |this| this.cursor_default())
            .on_click(cx.listener(|this, _, window, cx| {
                this.ask_about_sync(Some(Question::Delete), window, cx)
            }));
        let delete = div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(delete)
            .when(unreachable, |this| {
                this.child(
                    paragraph("Server currently unreachable. Try again later.", theme)
                        .debug_selector(|| "sync-delete-unreachable".into())
                        .italic(),
                )
            });
        let disconnect = button("sync-disconnect")
            .debug_selector(|| "sync-disconnect".into())
            .label("Disconnect from server")
            .outline()
            .on_click(cx.listener(|this, _, window, cx| {
                this.ask_about_sync(Some(Question::Disconnect), window, cx)
            }));
        let content = vec![
            introduction(theme, cx),
            render_server(theme, cx),
            section(
                "Device name",
                &["This name is shown on other devices above this device's tabs."],
                div()
                    .debug_selector(|| "sync-machine-name".into())
                    .w_full()
                    .child(Input::new(&dialog.machine_name).h(px(30.))),
                theme,
            ),
            section(
                "Sync key",
                &[
                    "Paste the sync key into Lazybird on another device to start syncing history, bookmarks and open \
                     tabs.",
                    "Any existing unsynced history and bookmarks will be synced. History items that you have removed will not \
                     be synced.",
                    "Treat your sync key like a password and store it somewhere secure, such as in a password manager. \
                     Do not share your sync key with anybody else.",
                ],
                render_copy_button(dialog, cx),
                theme,
            ),
            section(
                "Disconnect from server",
                &[
                    "This device will stop syncing its data with the server.",
                    "This will not delete the data on the server, and other devices that use the sync key will \
                     continue to work.",
                ],
                disconnect,
                theme,
            ),
            section(
                "Delete sync data",
                &[
                    DELETE_EFFECT,
                    "Your sync key will stop working on all of your devices. To sync again, connect to the \
                     server and copy the new sync key to them.",
                ],
                delete,
                theme,
            ),
        ];
        let footer = buttons([button("sync-close")
            .debug_selector(|| "sync-close".into())
            .label("Close")
            .on_click(cx.listener(|this, _, window, cx| this.close_sync_dialog(window, cx)))]);
        (content, footer)
    }

    fn render_sync_disconnection(
        &self,
        dialog: &SyncDialog,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, AnyElement) {
        let server = SyncClient::code(cx)
            .map(|code| code.server().to_owned())
            .unwrap_or_default();
        let (before, not, after) = (
            "This will ",
            "not",
            " delete the data on the server, and other devices that use the sync key will continue to work.",
        );
        let bold = gpui::HighlightStyle {
            color: Some(theme.text),
            font_weight: Some(gpui::FontWeight::BOLD),
            ..Default::default()
        };
        let keeps_data = selectable(format!("{before}{not}{after}"))
            .highlights([(before.len()..before.len() + not.len(), bold)]);
        let (reason, advice) = (
            "To reconnect to the same data, you will need your sync key. ",
            "Copy it before you disconnect.",
        );
        let needs_code = selectable(format!("{reason}{advice}"))
            .highlights([(reason.len()..reason.len() + advice.len(), bold)]);
        let content = vec![
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(paragraph("You are currently connected to:", theme))
                .child(div().text_size(px(13.)).child(selectable(server)))
                .into_any_element(),
            paragraph("After disconnecting, this device will stop syncing its data with the server.", theme)
            .into_any_element(),
            muted(theme).child(keeps_data).into_any_element(),
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .child(muted(theme).child(needs_code))
                .child(render_copy_button(dialog, cx))
                .into_any_element(),
            paragraph("If you wish to delete the sync data from the server, cancel this and instead choose “Delete sync \
                 data”.", theme)
            .into_any_element(),
            final_question("Disconnect from server?"),
        ];
        let footer = buttons([
            button("sync-disconnect-cancel")
                .debug_selector(|| "sync-disconnect-cancel".into())
                .label("Cancel")
                .ghost()
                .on_click(cx.listener(|this, _, window, cx| this.ask_about_sync(None, window, cx))),
            button("sync-disconnect-confirm")
                .debug_selector(|| "sync-disconnect-confirm".into())
                .label("Disconnect")
                .primary()
                .on_click(cx.listener(|this, _, window, cx| this.disconnect_sync(window, cx))),
        ]);
        (content, footer)
    }

    fn render_sync_deletion(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, AnyElement) {
        let busy = *SyncClient::state(cx) == SyncState::Busy;
        let content = vec![
            paragraph(DELETE_EFFECT, theme).into_any_element(),
            div()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(selectable(
                    "Your sync key will stop working on all of your devices. To sync again, connect to the \
                     server and copy the new sync key to them.",
                ))
                .into_any_element(),
            final_question("Delete sync data?"),
        ];
        let footer = buttons([
            button("sync-delete-cancel")
                .debug_selector(|| "sync-delete-cancel".into())
                .label("Cancel")
                .ghost()
                .on_click(cx.listener(|this, _, window, cx| this.ask_about_sync(None, window, cx))),
            button("sync-delete-confirm")
                .debug_selector(|| "sync-delete-confirm".into())
                .label("Delete sync data")
                .danger()
                .disabled(busy)
                .when(busy, |this| this.cursor_default())
                .on_click(cx.listener(|this, _, window, cx| this.delete_sync_data(window, cx))),
        ]);
        (content, footer)
    }

    fn ask_about_sync(
        &mut self,
        question: Option<Question>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(dialog) = &mut self.sync_dialog {
            // The question hides the field.
            if dialog.machine_name.focus_handle(cx).is_focused(window) {
                window.focus(&dialog.focus, cx);
            }
            dialog.question = question;
            cx.notify();
        }
    }
}

const DELETE_EFFECT: &str = "This will delete all of your data stored on the server and disconnect this device. All \
                             bookmarks and history on this device will stay in place.";

const MORE_INFO: &str = "https://lazybirdbrowser.com/sync";

fn introduction(theme: Theme, cx: &mut Context<Browser>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap_1()
        .child(paragraph("Lazybird Sync is a self-hostable service that syncs bookmarks, history and open tabs across devices.", theme))
        .child(
            div()
                .id("sync-more-info")
                .debug_selector(|| "sync-more-info".into())
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(12.))
                .text_color(theme.accent)
                .hover(|this| this.underline())
                .child("More info")
                .child(Icon::new(IconName::ExternalLink).size(px(12.)))
                .on_click(cx.listener(|this, _, window, cx| {
                    // The dialog would cover the page.
                    this.close_sync_dialog(window, cx);
                    this.open_urls(&[MORE_INFO.into()], window, cx);
                })),
        )
        .into_any_element()
}

fn render_copy_button(dialog: &SyncDialog, cx: &mut Context<Browser>) -> AnyElement {
    let label = if dialog.copied.is_some() {
        "Copied"
    } else {
        "Copy sync key"
    };
    let copy = button("sync-copy")
        .debug_selector(|| "sync-copy".into())
        .label(label)
        // In the question, the main button is the one that answers it.
        .map(|this| match dialog.question {
            Some(_) => this.outline(),
            None => this.primary(),
        })
        .on_click(cx.listener(|this, _, _, cx| {
            let Some(code) = SyncClient::code(cx).map(ToString::to_string) else {
                return;
            };
            cx.write_clipboard(ClipboardKind::Standard, ClipboardItem::new_string(code));
            if let Some(dialog) = &mut this.sync_dialog {
                dialog.copied = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(COPIED_TIME).await;
                    this.update(cx, |this, cx| {
                        if let Some(dialog) = &mut this.sync_dialog {
                            dialog.copied = None;
                            cx.notify();
                        }
                    })
                    .ok();
                }));
                cx.notify();
            }
        }));
    div()
        .debug_selector(move || format!("sync-copy: {label}"))
        .child(copy)
        .into_any_element()
}

fn render_server(theme: Theme, cx: &App) -> AnyElement {
    let server = SyncClient::code(cx)
        .map(|code| code.server().to_owned())
        .unwrap_or_default();
    let state = SyncClient::state(cx);
    let error: Option<SharedString> = match state {
        SyncState::Failed(error) => Some(error.clone().into()),
        _ => None,
    };
    let (icon, color, selector) = match state {
        _ if SyncClient::has_problem(cx) => (IconName::CircleX, cx.theme().danger, "sync-failed"),
        _ if SyncClient::time_since_sync(cx).is_some() => {
            (IconName::CircleCheck, cx.theme().success, "sync-connected")
        }
        _ => (IconName::Loader, theme.muted_text, "sync-waiting"),
    };
    let status = status(cx);
    let bookmarks = SyncClient::bookmark_count(cx).map(|count| counted(count, "bookmark"));
    let pages = match SyncClient::page_count(cx) {
        Some(count) => Some(counted(count, "history item")),
        None if *state == SyncState::Busy => Some("Counting history items…".into()),
        None => None,
    };
    let tabs = SyncClient::tab_count(cx).map(|count| counted(count, "open tab"));
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(heading("Current server"))
        .child(div().text_size(px(13.)).child(selectable(server)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .text_size(px(12.))
                .child(
                    div()
                        .debug_selector({
                            let status = status.clone();
                            move || format!("sync-status: {status}")
                        })
                        .italic()
                        .text_color(theme.muted_text)
                        .child(selectable(status)),
                )
                .child(
                    div()
                        .debug_selector(move || selector.into())
                        .text_color(color)
                        .child(Icon::new(icon).size(px(14.))),
                ),
        )
        .children(error.map(|error| {
            div()
                .debug_selector(|| "sync-error".into())
                .text_size(px(12.))
                .text_color(theme.warning)
                .child(selectable(error))
        }))
        .when(bookmarks.is_some(), |this| {
            this.child(
                div()
                    .pt_1()
                    .text_size(px(13.))
                    .child(selectable("Currently syncing:")),
            )
        })
        .children([bookmarks, pages, tabs].into_iter().flatten().map(|count| {
            div()
                .debug_selector({
                    let count = count.clone();
                    move || format!("sync-count: {count}")
                })
                .text_size(px(12.))
                .text_color(theme.muted_text)
                .child(selectable(count))
        }))
        .into_any_element()
}

fn heading(title: &'static str) -> gpui::Div {
    div()
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(selectable(title))
}

/// Above the buttons that answer it.
fn final_question(question: &'static str) -> AnyElement {
    heading(question).text_right().into_any_element()
}

/// Each text shows once in the dialog, so it is its own ID.
fn selectable(text: impl Into<SharedString>) -> SelectableText {
    let text = text.into();
    // With the order of painting, a selection can go across several texts.
    SelectableText::new(text.clone(), text).in_paint_order()
}

fn muted(theme: Theme) -> gpui::Div {
    div().text_size(px(12.)).text_color(theme.muted_text)
}

fn paragraph(text: &'static str, theme: Theme) -> gpui::Div {
    muted(theme).child(selectable(text))
}

fn section(
    title: &'static str,
    paragraphs: &[&'static str],
    button: impl IntoElement,
    theme: Theme,
) -> AnyElement {
    div()
        .flex_none()
        .pt_3()
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap_1()
        .child(heading(title))
        .children(paragraphs.iter().map(|text| paragraph(text, theme)))
        .child(div().pt_1().flex().child(button))
        .into_any_element()
}

/// The user wants the pointing hand in this dialog, unlike in the rest of the browser.
fn button(id: &'static str) -> Button {
    Button::new(id).cursor_pointer()
}

fn buttons<const N: usize>(buttons: [Button; N]) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .justify_end()
        .gap_2()
        .children(buttons)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn long_numbers_are_grouped() {
        let numbers = [0, 1, 999, 1000, 1234567].map(|count| counted(count, "page"));
        assert_eq!(
            numbers,
            [
                "0 pages",
                "1 page",
                "999 pages",
                "1,000 pages",
                "1,234,567 pages"
            ]
        );
    }
}
