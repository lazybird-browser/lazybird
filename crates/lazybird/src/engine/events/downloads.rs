use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStatus {
    InProgress,
    Paused,
    Completed,
    Canceled,
    Failed,
}

impl DownloadStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::InProgress | Self::Paused)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub path: PathBuf,
    pub status: DownloadStatus,
    /// Tells the user how far the download is, or why it failed.
    pub status_text: String,
    pub downloaded_size: u64,
    pub total_size: Option<u64>,
    pub bytes_per_second: Option<u64>,
    pub can_resume: bool,
    pub can_retry: bool,
    /// In seconds since the Unix epoch.
    pub created_time: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadAction {
    Pause,
    Resume,
    Cancel,
    Retry,
    /// Forgets a download that has ended.
    Remove,
}
