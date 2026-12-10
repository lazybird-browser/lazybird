//! The downloads, and the window that lists them: each one's progress, what it can do (pause, resume, cancel, retry),
//! and its file, which the window opens or shows in the Finder.

use std::{
    collections::HashSet,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, MouseButton, SharedString, Subscription,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, point, prelude::*, px,
    relative, size,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::{
    engine::{Download, DownloadAction, DownloadStatus, Engine},
    theme::Theme,
};

const TITLE_BAR_HEIGHT: f32 = 44.;
const TRAFFIC_LIGHTS_WIDTH: f32 = 86.;

/// The downloads the engine knows of, newest first.
pub struct Downloads {
    items: Vec<Download>,
    engine: Option<Engine>,
    theme: Theme,
    /// When the browser started, in seconds since the Unix epoch. The downloads from before are ones the user saw in an
    /// earlier run.
    started_at: i64,
    /// The downloads that were listed when the user last opened the downloads window.
    seen: HashSet<u64>,
}

impl Downloads {
    pub fn new(engine: Option<Engine>) -> Self {
        Self {
            items: Vec::new(),
            engine,
            theme: Theme::default(),
            started_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs() as i64),
            seen: HashSet::new(),
        }
    }

    /// The user opened the downloads window, which shows every download there is.
    pub fn mark_seen(&mut self, cx: &mut Context<Self>) {
        self.seen = self.items.iter().map(|item| item.id).collect();
        cx.notify();
    }

    /// Whether a download started since the user last opened the downloads window.
    pub fn has_unseen(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.created_time >= self.started_at && !self.seen.contains(&item.id))
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn update(&mut self, download: Download, cx: &mut Context<Self>) {
        match self.items.iter_mut().find(|item| item.id == download.id) {
            Some(item) => *item = download,
            None => {
                let index = self
                    .items
                    .iter()
                    .position(|item| item.created_time <= download.created_time)
                    .unwrap_or(self.items.len());
                self.items.insert(index, download);
            }
        }
        cx.notify();
    }

    pub fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        self.items.retain(|item| item.id != id);
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How far the downloads that are running are, together, if they know how big they are.
    pub fn active_progress(&self) -> Option<Option<f32>> {
        let active: Vec<&Download> = self
            .items
            .iter()
            .filter(|item| item.status == DownloadStatus::InProgress)
            .collect();
        if active.is_empty() {
            return None;
        }
        let total: Option<u64> = active.iter().map(|item| item.total_size).sum();
        let downloaded: u64 = active.iter().map(|item| item.downloaded_size).sum();
        Some(
            total
                .filter(|total| *total > 0)
                .map(|total| (downloaded as f32 / total as f32).min(1.)),
        )
    }

    fn act(&self, id: u64, action: DownloadAction) {
        if let Some(engine) = &self.engine {
            engine.download_action(id, action);
        }
    }

    fn clear_finished(&self) {
        for item in self.items.iter().filter(|item| !item.status.is_active()) {
            self.act(item.id, DownloadAction::Remove);
        }
    }
}

pub struct DownloadsWindow {
    downloads: Entity<Downloads>,
    _observation: Subscription,
}

/// Brings the downloads window to the front, unless it was closed.
pub fn activate(existing: Option<WindowHandle<DownloadsWindow>>, cx: &mut App) -> bool {
    existing.is_some_and(|window| {
        window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    })
}

/// Opens the downloads window.
pub fn open(
    downloads: &Entity<Downloads>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<DownloadsWindow>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(560.), px(520.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Downloads".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(15.))),
        }),
        app_owns_titlebar_drag: true,
        window_min_size: Some(size(px(380.), px(240.))),
        ..Default::default()
    };
    let downloads = downloads.clone();
    cx.open_window(options, move |_, cx| {
        cx.new(|cx| DownloadsWindow {
            _observation: cx.observe(&downloads, |_, _, cx| cx.notify()),
            downloads,
        })
    })
}

impl Render for DownloadsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let downloads = self.downloads.read(cx);
        let theme = downloads.theme;
        let has_finished = downloads.items.iter().any(|item| !item.status.is_active());
        let items = downloads.items.clone();
        window.set_window_title("Downloads");

        let list: Vec<_> = items
            .iter()
            .map(|item| self.render_item(item, theme).into_any_element())
            .collect();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .child(
                div()
                    .h(px(TITLE_BAR_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(TRAFFIC_LIGHTS_WIDTH))
                    .pr_3()
                    .bg(theme.chrome)
                    .border_b_1()
                    .border_color(theme.border)
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(
                        div()
                            .flex_1()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Downloads"),
                    )
                    .when(has_finished, |this| {
                        this.child(
                            div()
                                .id("clear-downloads")
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .text_color(theme.muted_text)
                                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child("Clear")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.downloads.read(cx).clear_finished()
                                })),
                        )
                    }),
            )
            .child(if list.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_color(theme.muted_text)
                    .child(Icon::new(IconName::Download).size(px(28.)))
                    .child("Nothing downloaded yet")
                    .into_any_element()
            } else {
                div()
                    .id("downloads")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(list)
                    .into_any_element()
            })
    }
}

impl DownloadsWindow {
    fn render_item(&self, item: &Download, theme: Theme) -> impl IntoElement {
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
        let is_done = item.status == DownloadStatus::Completed;
        let path = item.path.clone();

        let button = |id: (&'static str, u64), icon: IconName, tooltip: &'static str| {
            div()
                .id(id)
                .flex_none()
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .cursor_pointer()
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
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                downloads.read(cx).act(id, action)
            }
        };

        div()
            .id(("download", id))
            .p_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded_lg()
            .hover(|this| this.bg(theme.hover.opacity(0.6)))
            .when(is_done, |this| {
                let path = path.clone();
                this.cursor_pointer().on_click(move |event, _, cx| {
                    if event.click_count() == 2 {
                        cx.open_with_system(&path)
                    }
                })
            })
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_lg()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .text_color(match item.status {
                        DownloadStatus::Failed => theme.warning,
                        DownloadStatus::Completed => theme.accent,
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
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(11.))
                            .text_color(if item.status == DownloadStatus::Failed {
                                theme.warning
                            } else {
                                theme.muted_text
                            })
                            .child(status_line(item)),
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
                            button(("reveal", id), IconName::FolderOpen, "Show in Finder")
                                .on_click(move |_, _, cx| cx.reveal_path(&path)),
                        )
                    })
                    .when(!item.status.is_active(), |this| {
                        this.child(
                            button(("remove", id), IconName::Trash, "Remove from List")
                                .on_click(act(DownloadAction::Remove)),
                        )
                    }),
            )
    }
}

/// What the download is doing, in a line under its name.
fn status_line(item: &Download) -> String {
    match item.status {
        DownloadStatus::InProgress if item.is_waiting_to_retry => {
            "Waiting to try again\u{2026}".into()
        }
        DownloadStatus::InProgress => {
            let mut line = match item.total_size {
                Some(total) => format!(
                    "{} of {}",
                    format_size(item.downloaded_size),
                    format_size(total)
                ),
                None => format_size(item.downloaded_size),
            };
            if let Some(rate) = item.bytes_per_second.filter(|rate| *rate > 0) {
                line.push_str(&format!(" \u{2014} {}/s", format_size(rate)));
                if let Some(total) = item.total_size
                    && total > item.downloaded_size
                {
                    let seconds = (total - item.downloaded_size) / rate;
                    line.push_str(&format!(
                        ", {} left",
                        format_duration(Duration::from_secs(seconds))
                    ));
                }
            }
            line
        }
        DownloadStatus::Paused => format!("Paused \u{2014} {}", format_size(item.downloaded_size)),
        DownloadStatus::Completed => {
            format_size(item.total_size.unwrap_or(item.downloaded_size))
                + " \u{2014} "
                + host_of(&item.url)
        }
        DownloadStatus::Canceled => "Canceled".into(),
        DownloadStatus::Failed => item
            .error
            .clone()
            .map_or_else(|| "Failed".into(), |error| format!("Failed: {error}")),
    }
}

fn host_of(url: &str) -> &str {
    url.split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .unwrap_or(url)
}

fn file_icon(name: &str) -> IconName {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "avif") => {
            IconName::FileImage
        }
        Some("zip" | "gz" | "tgz" | "xz" | "bz2" | "7z" | "rar" | "dmg" | "pkg") => {
            IconName::FileArchive
        }
        Some("mp4" | "mov" | "webm" | "mkv" | "avi") => IconName::FileVideoCamera,
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a") => IconName::FileMusic,
        Some("pdf" | "txt" | "md" | "doc" | "docx" | "rtf") => IconName::FileText,
        Some("rs" | "js" | "ts" | "py" | "c" | "cpp" | "h" | "json" | "html" | "css") => {
            IconName::FileCode
        }
        _ => IconName::File,
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000. && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else if value >= 100. {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h {} min", seconds / 3600, (seconds % 3600) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_people_write_them() {
        assert_eq!(format_size(512), "512 bytes");
        assert_eq!(format_size(1_500), "1.5 KB");
        assert_eq!(format_size(250_000_000), "250 MB");
        assert_eq!(format_duration(Duration::from_secs(90)), "2 min");
    }
}
