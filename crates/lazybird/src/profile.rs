use std::{
    ffi::OsString,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, ErrorKind, Write as _},
    path::{Path, PathBuf},
};
#[cfg(unix)]
use std::{
    fs::Permissions,
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _},
};

use anyhow::{Context as _, Result};
use parking_lot::Mutex;
use serde::{Serialize, de::DeserializeOwned};

pub fn profile_directory() -> Result<PathBuf> {
    if let Some(directory) = std::env::var_os("LAZYBIRD_PROFILE_DIR") {
        return Ok(PathBuf::from(directory));
    }
    Ok(application_data_directory()?
        .join("Lazybird")
        .join("Profile"))
}

/// Where the installers of newer releases go. The uninstaller deletes it.
pub fn updates_directory() -> Result<PathBuf> {
    Ok(application_data_directory()?
        .join("Lazybird")
        .join("Updates"))
}

/// Only the user can open the directory. A directory that exists keeps its mode. On Windows, the user's own folder
/// already keeps other users out.
pub fn create_profile_directory(directory: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(directory)
}

/// The system's directory for the data of applications.
#[cfg(windows)]
fn application_data_directory() -> Result<PathBuf> {
    let directory = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(directory))
}

/// The system's directory for the data of applications.
#[cfg(not(windows))]
fn application_data_directory() -> Result<PathBuf> {
    let home = std::env::home_dir().context("The home directory is unknown")?;
    Ok(std::cfg_select! {
        target_os = "macos" => home.join("Library/Application Support"),
        _ => std::env::var_os("XDG_DATA_HOME")
            .filter(|directory| !directory.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share")),
    })
}

/// Where a file goes that the user saves, unless they choose another place.
pub fn downloads_directory() -> Option<PathBuf> {
    // Ladybird finds the folder the same way.
    if cfg!(not(windows))
        && let Some(directory) = std::env::var_os("XDG_DOWNLOAD_DIR").filter(|it| !it.is_empty())
    {
        return Some(PathBuf::from(directory));
    }
    std::env::home_dir().map(|home| home.join("Downloads"))
}

/// Returns `None` when the file does not exist or cannot be read. A file that cannot be read moves aside, so that the
/// next save does not destroy what it holds.
pub fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let error = match fs::read(path) {
        Ok(contents) => match serde_json::from_slice(&contents) {
            Ok(value) => return Some(value),
            Err(error) => io::Error::from(error),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => error,
    };
    let aside = free_damaged_path(path);
    match fs::rename(path, &aside) {
        Ok(()) => log::error!(
            "Unable to read {}: {error}. It is now {}",
            path.display(),
            aside.display()
        ),
        Err(rename_error) => log::error!(
            "Unable to read {}: {error}. Unable to move it aside: {rename_error}",
            path.display()
        ),
    }
    None
}

pub fn save_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    replace_file(path, &serde_json::to_vec_pretty(value)?)
}

/// A crash leaves either the old file or the new one, never a part of one. Only the user can read the new file: the
/// session has every open URL.
pub fn replace_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    // The session saves from a background thread and, at quit, from the main one. Both use the same partial file.
    static SAVING: Mutex<()> = Mutex::new(());
    let _saving = SAVING.lock();

    // Renaming onto a symbolic link would replace the link, not the file that the user keeps elsewhere.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let partial = with_suffix(&path, ".partial");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&partial)?;
    // A partial file that a crash left keeps the mode it has.
    #[cfg(unix)]
    file.set_permissions(Permissions::from_mode(0o600))?;
    file.write_all(contents)?;
    // Without this, a power failure after the rename can leave an empty file.
    file.sync_all()?;
    fs::rename(&partial, &path)
}

fn free_damaged_path(path: &Path) -> PathBuf {
    let first = with_suffix(path, ".damaged");
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|number| with_suffix(path, &format!(".damaged-{number}")))
        .find(|path| !path.exists())
        .expect("a free number exists")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_replaces_the_old_one_and_leaves_nothing_else() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.json");
        save_json(&path, &["a longer first value"]).unwrap();
        save_json(&path, &["b"]).unwrap();
        assert_eq!(load_json::<Vec<String>>(&path), Some(vec!["b".into()]));
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_profile() {
        let directory = tempfile::tempdir().unwrap();
        let profile = directory.path().join("Lazybird/Profile");
        create_profile_directory(&profile).unwrap();
        assert_eq!(mode(&profile), 0o700);

        let path = profile.join("state.json");
        save_json(&path, &["new"]).unwrap();
        assert_eq!(mode(&path), 0o600);

        let partial = with_suffix(&path, ".partial");
        fs::write(&partial, "[").unwrap();
        fs::set_permissions(&partial, Permissions::from_mode(0o644)).unwrap();
        save_json(&path, &["over a partial file"]).unwrap();
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn a_save_that_fails_keeps_the_old_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.json");
        save_json(&path, &["old"]).unwrap();
        // A directory in the place of the partial file makes the save fail before the rename.
        fs::create_dir(with_suffix(&path, ".partial")).unwrap();
        assert!(save_json(&path, &["new"]).is_err());
        assert_eq!(load_json::<Vec<String>>(&path), Some(vec!["old".into()]));
    }

    #[cfg(unix)]
    #[test]
    fn a_save_through_a_symbolic_link_keeps_the_link() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("elsewhere.json");
        let link = directory.path().join("state.json");
        fs::write(&file, "[]").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        save_json(&link, &["new"]).unwrap();
        assert!(link.is_symlink());
        assert_eq!(load_json::<Vec<String>>(&file), Some(vec!["new".into()]));
    }

    #[test]
    fn each_damaged_file_is_kept() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.json");
        assert_eq!(load_json::<Vec<String>>(&path), None);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);

        // The second is not UTF-8.
        for damaged in [&b"[\"cut o"[..], &b"[\"\xff\"]"[..]] {
            fs::write(&path, damaged).unwrap();
            assert_eq!(load_json::<Vec<String>>(&path), None);
            assert!(!path.exists());
        }
        assert_eq!(
            fs::read(with_suffix(&path, ".damaged")).unwrap(),
            b"[\"cut o"
        );
        assert_eq!(
            fs::read(with_suffix(&path, ".damaged-2")).unwrap(),
            b"[\"\xff\"]"
        );
    }
}
