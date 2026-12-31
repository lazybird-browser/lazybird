//! The system's open dialog, as GPUI shows it. GPUI cannot limit the files to the types asked for, so the dialog allows
//! any file: https://github.com/zed-industries/gpui/discussions/939

use std::path::PathBuf;

use gpui::{AsyncWindowContext, PathPromptOptions};

/// `prompt` labels the dialog's default button. Returns no files when the user cancels. The dialog stays open when the
/// future drops, as GPUI cannot close it, and its files then go nowhere.
pub async fn choose_files(
    allow_multiple: bool,
    _accept: Vec<String>,
    prompt: &str,
    cx: &mut AsyncWindowContext,
) -> Vec<PathBuf> {
    let options = PathPromptOptions {
        files: true,
        directories: false,
        multiple: allow_multiple,
        starting_directory: None,
        prompt: Some(prompt.to_owned().into()),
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
