//! Outside macOS, GPUI's open dialog chooses the files. It cannot limit the files to the types that a page's file input
//! accepts, so it allows any file.

use std::path::PathBuf;

use gpui::{AsyncWindowContext, PathPromptOptions};

/// Returns no files when the user cancels.
pub async fn choose_files(
    allow_multiple: bool,
    _accept: Vec<String>,
    cx: &mut AsyncWindowContext,
) -> Vec<PathBuf> {
    let options = PathPromptOptions {
        files: true,
        directories: false,
        multiple: allow_multiple,
        prompt: None,
    };
    let Ok(receiver) = cx.update(|_, cx| cx.prompt_for_paths(options)) else {
        return Vec::new();
    };
    match receiver.await {
        Ok(Ok(paths)) => paths.unwrap_or_default(),
        Ok(Err(error)) => {
            log::error!("Unable to show the open dialog: {error:#}");
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}
