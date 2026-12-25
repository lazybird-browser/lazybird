use super::*;

pub(super) unsafe extern "C" fn on_download_changed(
    context: *mut c_void,
    download: *const sys::LbDownload,
) {
    // SAFETY: The engine calls back with its context and a download. Its strings are valid for the call.
    let (shared, download) = unsafe { (shared(context), &*download) };
    // SAFETY: As above.
    let text = |string| unsafe { lb_string(string) };
    let download = Download {
        id: download.id,
        url: text(download.url).unwrap_or_default(),
        path: text(download.path).unwrap_or_default().into(),
        status: match download.status {
            sys::LB_DOWNLOAD_PAUSED => DownloadStatus::Paused,
            sys::LB_DOWNLOAD_COMPLETED => DownloadStatus::Completed,
            sys::LB_DOWNLOAD_CANCELED => DownloadStatus::Canceled,
            sys::LB_DOWNLOAD_FAILED => DownloadStatus::Failed,
            _ => DownloadStatus::InProgress,
        },
        downloaded_size: download.downloaded_size,
        total_size: u64::try_from(download.total_size).ok(),
        bytes_per_second: u64::try_from(download.bytes_per_second).ok(),
        error: text(download.error),
        can_resume: download.can_resume,
        can_retry: download.can_retry,
        is_waiting_to_retry: download.is_waiting_to_retry,
        created_time: download.created_time,
    };
    shared.send(EngineEvent::DownloadChanged(download));
}

pub(super) unsafe extern "C" fn on_download_removed(context: *mut c_void, id: u64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::DownloadRemoved(id));
}

pub(super) unsafe extern "C" fn on_open_downloaded_file(
    context: *mut c_void,
    path: sys::LbString,
    reveal: bool,
) {
    // SAFETY: The engine calls back with its context, and the path is valid for the call.
    let (shared, path) = unsafe { (shared(context), lb_string(path)) };
    if let Some(path) = path {
        shared.send(EngineEvent::OpenDownloadedFile {
            path: path.into(),
            reveal,
        });
    }
}

pub(super) unsafe extern "C" fn on_choose_save_path(
    context: *mut c_void,
    request: u64,
    suggested_path: *const c_char,
    suggested_path_length: usize,
) {
    // SAFETY: The engine calls back with its context and a valid string.
    let (shared, suggested_path) = unsafe {
        (
            shared(context),
            string(suggested_path, suggested_path_length),
        )
    };
    shared.send(EngineEvent::ChooseSavePath {
        request,
        suggested_path: suggested_path.unwrap_or_default().into(),
    });
}

pub(super) unsafe extern "C" fn on_download_finished(
    context: *mut c_void,
    name: *const c_char,
    name_length: usize,
    path: *const c_char,
    path_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, name, path) = unsafe {
        (
            shared(context),
            string(name, name_length),
            string(path, path_length),
        )
    };
    shared.send(EngineEvent::DownloadFinished {
        name: name.unwrap_or_default(),
        path: path.unwrap_or_default().into(),
    });
}
