use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, ClickEvent, ClipboardItem, ClipboardKind, Context, FocusHandle,
    KeyDownEvent, MouseButton, SharedString, Window, anchored, deferred, div, prelude::*, px,
    relative,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use super::{Browser, page_popups::Entry};
use crate::{
    downloads::{file_icon, speed_text},
    engine::{Download, DownloadAction, DownloadStatus},
    theme::Theme,
};

const PANEL_WIDTH: f32 = 400.;
const ROW_HEIGHT: f32 = 52.;
/// As in Ladybird, the list grows to three downloads. Past that, it scrolls with half of the next one in view.
const FULLY_VISIBLE_ROWS: f32 = 3.;

pub(super) struct DownloadsPanel {
    /// The panel takes the keyboard. So Escape closes it.
    focus: FocusHandle,
}

impl Browser {
    pub(super) fn toggle_downloads_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.downloads_panel.is_some() {
            self.close_downloads_panel(cx);
            self.focus_page(window, cx);
            return;
        }
        self.open_downloads_panel(window, cx);
    }

    pub(crate) fn open_downloads_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.downloads_panel.is_some() {
            return;
        }
        self.downloads.update(cx, |downloads, cx| {
            downloads.mark_seen(cx);
            downloads.check_for_missing_files(cx);
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.downloads_panel = Some(DownloadsPanel { focus });
        cx.notify();
    }

    fn close_downloads_panel(&mut self, cx: &mut Context<Self>) {
        if self.downloads_panel.take().is_some() {
            // The panel showed the downloads that came while it was open.
            self.downloads
                .update(cx, |downloads, cx| downloads.mark_seen(cx));
            cx.notify();
        }
    }

    fn show_all_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_downloads_panel(cx);
        self.show_browser_page("about:downloads", window, cx);
    }

    pub(super) fn render_downloads_panel(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel = self.downloads_panel.as_ref()?;
        let items = self.downloads.read(cx).items().to_vec();
        let has_finished = items.iter().any(|item| !item.status.is_active());
        let rows: Vec<AnyElement> = items
            .iter()
            .map(|item| {
                let file_is_missing = self.downloads.read(cx).file_is_missing(item.id);
                self.render_download_row(item, file_is_missing, theme, cx)
            })
            .collect();

        let header = div()
            .px_3()
            .pb_1()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Downloads"),
            )
            .child(
                div()
                    .id("clear-downloads")
                    .debug_selector(|| "clear-downloads".into())
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .text_size(px(12.))
                    .text_color(theme.muted_text)
                    .when(has_finished, |this| {
                        this.hover(|this| this.bg(theme.hover).text_color(theme.text))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.downloads.read(cx).clear_finished()
                            }))
                    })
                    .when(!has_finished, |this| this.opacity(0.5))
                    .child("Clear Finished"),
            );

        let list = if rows.is_empty() {
            div()
                .h(px(80.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted_text)
                .child("No downloads")
                .into_any_element()
        } else {
            div()
                .id("downloads-list")
                .max_h(px(ROW_HEIGHT * (FULLY_VISIBLE_ROWS + 0.5)))
                .overflow_y_scroll()
                .px_1()
                .flex()
                .flex_col()
                .children(rows)
                .into_any_element()
        };

        let show_all = div()
            .id("show-all-downloads")
            .debug_selector(|| "show-all-downloads".into())
            .mx_1()
            .px_2()
            .h(px(30.))
            .flex()
            .items_center()
            .rounded_md()
            .hover(|this| this.bg(theme.hover))
            .child("Show All Downloads")
            .on_click(cx.listener(|this, _, window, cx| this.show_all_downloads(window, cx)));

        let card = div()
            .id("downloads-panel")
            .debug_selector(|| "downloads-panel".into())
            .track_focus(&panel.focus)
            .key_context("DownloadsPanel")
            .occlude()
            .w(px(PANEL_WIDTH))
            .py_2()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_xl()
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The button toggles the panel itself. So a press on it must not close the panel first.
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                // A press on the menu of a download is outside the panel too.
                if !this.page_popup_is_open()
                    && !this.downloads_button.get().contains(&event.position)
                {
                    this.close_downloads_panel(cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_downloads_panel(cx);
                    this.focus_page(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(header)
            .child(list)
            .child(div().mx_3().h(px(1.)).bg(theme.border))
            .child(show_all);

        // The panel is drawn inside the downloads button, so it takes the button's place from the same layout. Bounds
        // that the button records as it paints are a frame late, and the button only shows once the panel opens.
        // It hangs under the button in the toolbar, and stands above it in the sidebar's footer.
        let (anchor, corner) = if self.toolbar_in_sidebar() {
            (div().left_0().top(px(-6.)), Anchor::BottomLeft)
        } else {
            (div().right_0().bottom(px(-6.)), Anchor::TopRight)
        };
        Some(
            anchor
                .absolute()
                .size_0()
                .child(
                    deferred(
                        anchored()
                            .anchor(corner)
                            .snap_to_window_with_margin(px(8.))
                            .child(card),
                    )
                    .with_priority(1),
                )
                .into_any_element(),
        )
    }

    fn show_download_menu(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let downloads = self.downloads.read(cx);
        let Some(item) = downloads.items().iter().find(|item| item.id == id).cloned() else {
            return;
        };
        let is_done =
            item.status == DownloadStatus::Completed && !downloads.file_is_missing(item.id);
        let act = |label: &'static str, action: DownloadAction| {
            let downloads = self.downloads.clone();
            Entry::item(
                label,
                Rc::new(move |_, cx| downloads.read(cx).act(id, action)),
            )
        };
        let mut entries = Vec::new();
        if is_done {
            let (to_open, to_reveal) = (item.path.clone(), item.path.clone());
            entries.extend([
                Entry::item("Open", Rc::new(move |_, cx| cx.open_with_system(&to_open))),
                Entry::item(
                    crate::platform_text::SHOW_IN_FILE_MANAGER,
                    Rc::new(move |_, cx| cx.reveal_path(&to_reveal)),
                ),
            ]);
        }
        if item.status == DownloadStatus::InProgress && item.can_resume {
            entries.push(act("Pause", DownloadAction::Pause));
        }
        if item.status == DownloadStatus::Paused {
            entries.push(act("Resume", DownloadAction::Resume));
        }
        if item.status.is_active() {
            entries.push(act("Cancel", DownloadAction::Cancel));
        }
        if item.can_retry
            && matches!(
                item.status,
                DownloadStatus::Failed | DownloadStatus::Canceled
            )
        {
            entries.push(act("Try Again", DownloadAction::Retry));
        }
        let url = item.url;
        let has_url = !url.is_empty();
        entries.extend([
            Entry::Separator,
            Entry::item(
                "Copy Download Link",
                Rc::new(move |_, cx| {
                    cx.write_clipboard(
                        ClipboardKind::Standard,
                        ClipboardItem::new_string(url.clone()),
                    )
                }),
            )
            .enabled(has_url),
        ]);
        if !item.status.is_active() {
            entries.push(Entry::Separator);
            entries.push(act("Remove from List", DownloadAction::Remove));
        }
        self.show_chrome_menu(entries, window, cx);
    }

    fn render_download_row(
        &self,
        item: &Download,
        file_is_missing: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = item.id;
        let name: SharedString = item
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| item.url.clone())
            .into();
        let progress = match (item.status, item.total_size) {
            (DownloadStatus::InProgress | DownloadStatus::Paused, Some(total)) if total > 0 => {
                Some((item.downloaded_size as f32 / total as f32).min(1.))
            }
            _ => None,
        };
        let is_done = item.status == DownloadStatus::Completed && !file_is_missing;
        let path = item.path.clone();

        let button = |id: (&'static str, u64), icon: IconName, tooltip: &'static str| {
            div()
                .id(id)
                .debug_selector(move || format!("{}-{}", id.0, id.1))
                .flex_none()
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .text_color(theme.muted_text)
                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                .child(Icon::new(icon).size(px(15.)))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tooltip).build(window, cx)
                })
        };
        let downloads = self.downloads.clone();
        let act = move |action: DownloadAction| {
            let downloads = downloads.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                // A click on a button would otherwise also reach the row, which opens the file.
                cx.stop_propagation();
                downloads.read(cx).act(id, action)
            }
        };

        let status_text = if file_is_missing {
            "Moved or deleted".to_owned()
        } else {
            item.status_text.clone()
        };
        let speed = item
            .bytes_per_second
            .filter(|_| item.status == DownloadStatus::InProgress)
            .map(speed_text);

        div()
            .id(("download", id))
            .debug_selector(move || format!("download-{id}"))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .px_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded_md()
            .hover(|this| this.bg(theme.hover.opacity(0.6)))
            .when(is_done, |this| {
                let path = path.clone();
                this.on_click(move |_, _, cx| cx.open_with_system(&path))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_download_menu(id, window, cx)
                }),
            )
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_lg()
                    .bg(theme.chrome)
                    .border_1()
                    .border_color(theme.border)
                    .text_color(match item.status {
                        DownloadStatus::Failed => theme.warning,
                        DownloadStatus::Completed if !file_is_missing => theme.accent,
                        _ => theme.muted_text,
                    })
                    .child(Icon::new(file_icon(&name)).size(px(18.))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(item.status == DownloadStatus::Canceled, |this| {
                                this.line_through().text_color(theme.muted_text)
                            })
                            .when(file_is_missing, |this| this.text_color(theme.muted_text))
                            .child(name),
                    )
                    .when_some(progress, |this, progress| {
                        this.child(
                            div()
                                .h(px(4.))
                                .w_full()
                                .rounded_full()
                                .bg(theme.border)
                                .child(div().h_full().w(relative(progress)).rounded_full().bg(
                                    if item.status == DownloadStatus::Paused {
                                        theme.muted_text
                                    } else {
                                        theme.accent
                                    },
                                )),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .whitespace_nowrap()
                            .text_size(px(11.))
                            .text_color(if item.status == DownloadStatus::Failed {
                                theme.warning
                            } else {
                                theme.muted_text
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .debug_selector({
                                        let status_text = status_text.clone();
                                        move || format!("download-{id}-status: {status_text}")
                                    })
                                    .child(status_text),
                            )
                            .when_some(speed, |this, speed| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .debug_selector({
                                            let speed = speed.clone();
                                            move || format!("download-{id}-speed: {speed}")
                                        })
                                        .child(speed),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .when(
                        item.status == DownloadStatus::InProgress && item.can_resume,
                        |this| {
                            this.child(
                                button(("pause", id), IconName::Pause, "Pause")
                                    .on_click(act(DownloadAction::Pause)),
                            )
                        },
                    )
                    .when(item.status == DownloadStatus::Paused, |this| {
                        this.child(
                            button(("resume", id), IconName::Play, "Resume")
                                .on_click(act(DownloadAction::Resume)),
                        )
                    })
                    .when(item.status.is_active(), |this| {
                        this.child(
                            button(("cancel", id), IconName::X, "Cancel")
                                .on_click(act(DownloadAction::Cancel)),
                        )
                    })
                    .when(
                        matches!(
                            item.status,
                            DownloadStatus::Failed | DownloadStatus::Canceled
                        ) && item.can_retry,
                        |this| {
                            this.child(
                                button(("retry", id), IconName::RotateCw, "Try Again")
                                    .on_click(act(DownloadAction::Retry)),
                            )
                        },
                    )
                    .when(is_done, |this| {
                        this.child(
                            button(
                                ("reveal", id),
                                IconName::FolderOpen,
                                crate::platform_text::SHOW_IN_FILE_MANAGER,
                            )
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                cx.reveal_path(&path)
                            }),
                        )
                    })
                    .when(!item.status.is_active(), |this| {
                        this.child(
                            button(("remove", id), IconName::Trash, "Remove from List")
                                .on_click(act(DownloadAction::Remove)),
                        )
                    }),
            )
            .into_any_element()
    }
}
