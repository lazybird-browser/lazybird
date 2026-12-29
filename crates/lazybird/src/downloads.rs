use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::Context;
use gpui_kit_assets::IconName;

use crate::engine::{Download, DownloadAction, DownloadStatus, Engine};

/// What an update of a download means for the browser. Both are false for the downloads of an earlier run.
pub struct DownloadProgress {
    /// The browser did not know the download yet.
    pub started: bool,
    /// The download is complete, and was not at the last update.
    pub finished: bool,
}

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

    pub fn update(&mut self, download: Download, cx: &mut Context<Self>) -> DownloadProgress {
        let is_new_this_run = download.created_time >= self.started_at;
        let was_finished = self
            .items
            .iter()
            .find(|item| item.id == download.id)
            .map(|item| item.status == DownloadStatus::Completed);
        let finished = is_new_this_run
            && download.status == DownloadStatus::Completed
            && was_finished != Some(true);
        if finished {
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
        DownloadProgress {
            started: is_new_this_run && was_finished.is_none(),
            finished,
        }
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

    /// `None` when no download runs. `Some(None)` when no running download knows its total size. A download of unknown
    /// size doesn't count toward the progress of the others.
    pub fn active_progress(&self) -> Option<Option<f32>> {
        let mut is_active = false;
        let mut downloaded = 0;
        let mut total = 0;
        for item in &self.items {
            if item.status != DownloadStatus::InProgress {
                continue;
            }
            is_active = true;
            if let Some(size) = item.total_size {
                downloaded += item.downloaded_size.min(size);
                total += size;
            }
        }
        is_active.then(|| (total > 0).then(|| downloaded as f32 / total as f32))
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

/// In the decimal units of Ladybird's download sizes, which show beside it.
pub fn speed_text(bytes_per_second: u64) -> String {
    let (divisor, unit) = match bytes_per_second {
        0..1_000 => return format!("{bytes_per_second} bytes/s"),
        1_000..1_000_000 => (1e3, "KB"),
        1_000_000..1_000_000_000 => (1e6, "MB"),
        _ => (1e9, "GB"),
    };
    format!("{:.1} {unit}/s", bytes_per_second as f64 / divisor)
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
