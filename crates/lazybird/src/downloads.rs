use std::{
    collections::HashSet,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::Context;
use gpui_kit_assets::IconName;

use crate::engine::{Download, DownloadAction, DownloadStatus, Engine};

/// The downloads stay in order, newest first.
pub struct Downloads {
    items: Vec<Download>,
    engine: Option<Engine>,
    /// The time when the browser started, in seconds since the Unix epoch. The user saw the older downloads in an
    /// earlier run.
    started_at: i64,
    seen: HashSet<u64>,
    /// The downloads that finished while the panel was closed. The downloads button has a dot until the panel opens.
    finished_unseen: HashSet<u64>,
    /// The completed downloads whose file was moved or deleted, as of when the panel last opened.
    missing_files: HashSet<u64>,
}

impl Downloads {
    pub fn new(engine: Option<Engine>) -> Self {
        Self {
            items: Vec::new(),
            engine,
            started_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs() as i64),
            seen: HashSet::new(),
            finished_unseen: HashSet::new(),
            missing_files: HashSet::new(),
        }
    }

    /// Call this when the user opens the downloads panel. The panel shows every download.
    pub fn mark_seen(&mut self, cx: &mut Context<Self>) {
        self.seen = self.items.iter().map(|item| item.id).collect();
        self.finished_unseen.clear();
        cx.notify();
    }

    /// Call this when the panel opens. A file can be moved or deleted at any time, and the downloads of earlier runs are
    /// the likeliest to be gone.
    pub fn check_for_missing_files(&mut self, cx: &mut Context<Self>) {
        self.missing_files = self
            .items
            .iter()
            .filter(|item| item.status == DownloadStatus::Completed && !item.path.exists())
            .map(|item| item.id)
            .collect();
        cx.notify();
    }

    pub fn file_is_missing(&self, id: u64) -> bool {
        self.missing_files.contains(&id)
    }

    pub fn has_unseen(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.created_time >= self.started_at && !self.seen.contains(&item.id))
    }

    pub fn has_finished_unseen(&self) -> bool {
        !self.finished_unseen.is_empty()
    }

    pub fn items(&self) -> &[Download] {
        &self.items
    }

    /// Returns true when the download started in this run and the browser did not know it yet.
    pub fn update(&mut self, download: Download, cx: &mut Context<Self>) -> bool {
        let is_new_this_run = download.created_time >= self.started_at;
        let was_finished = self
            .items
            .iter()
            .find(|item| item.id == download.id)
            .map(|item| item.status == DownloadStatus::Completed);
        if is_new_this_run
            && download.status == DownloadStatus::Completed
            && was_finished != Some(true)
        {
            self.finished_unseen.insert(download.id);
        }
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
        is_new_this_run && was_finished.is_none()
    }

    pub fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        self.items.retain(|item| item.id != id);
        self.finished_unseen.remove(&id);
        self.missing_files.remove(&id);
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// `None` when no download runs. `Some(None)` when a running download does not know its total size.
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

    pub fn act(&self, id: u64, action: DownloadAction) {
        if let Some(engine) = &self.engine {
            engine.download_action(id, action);
        }
    }

    pub fn clear_finished(&self) {
        for item in self.items.iter().filter(|item| !item.status.is_active()) {
            self.act(item.id, DownloadAction::Remove);
        }
    }
}

pub fn status_line(item: &Download) -> String {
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

pub fn file_icon(name: &str) -> IconName {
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
