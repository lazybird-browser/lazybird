use std::path::PathBuf;

use anyhow::{Context as _, Result};

pub fn profile_directory() -> Result<PathBuf> {
    if let Some(directory) = std::env::var_os("LAZYBIRD_PROFILE_DIR") {
        return Ok(PathBuf::from(directory));
    }
    Ok(application_data_directory()?.join("Lazybird/Profile"))
}

/// The system's directory for the data of applications.
fn application_data_directory() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    Ok(std::cfg_select! {
        target_os = "macos" => home.join("Library/Application Support"),
        _ => std::env::var_os("XDG_DATA_HOME")
            .filter(|directory| !directory.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share")),
    })
}
