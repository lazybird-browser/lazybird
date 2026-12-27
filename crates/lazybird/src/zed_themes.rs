//! Themes from Zed's extensions. Lazybird finds them through Zed's extension API, as Zed's extensions page does, and
//! keeps the ones the user installs in its own profile, apart from Zed's.

use std::{
    io::Read,
    path::{Component, Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

const API: &str = "https://api.zed.dev";
/// The newest extension schema whose themes Lazybird reads, as Zed's `SchemaVersion::CURRENT`.
const MAX_SCHEMA_VERSION: &str = "1";
/// An extension's archive holds its themes and little else. A bigger one is not a theme extension.
const MAX_ARCHIVE_SIZE: u64 = 32 * 1024 * 1024;
const MAX_THEME_FILE_SIZE: u64 = 4 * 1024 * 1024;
/// Gzip can make repetitive data about 1000 times smaller, so a small archive could unpack to more than the memory holds.
const MAX_UNPACKED_SIZE: u64 = 64 * 1024 * 1024;
const MAX_THEME_FILES: usize = 100;

/// An extension that provides themes, as Zed's extension API describes it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ThemeExtension {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub download_count: u64,
}

/// One theme family file of an extension, as `themes/<name>.json` in the extension.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeFile {
    pub name: String,
    pub contents: String,
}

/// Where the theme extensions come from. Tests use a source of their own.
pub trait ThemeSource: Send + Sync {
    /// An empty query lists the extensions, the most downloaded first.
    fn search(&self, query: &str) -> Result<Vec<ThemeExtension>>;
    fn download(&self, id: &str) -> Result<Vec<ThemeFile>>;
}

pub struct ZedExtensionApi {
    agent: ureq::Agent,
}

impl ZedExtensionApi {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent(format!("Lazybird/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { agent }
    }
}

#[derive(Deserialize)]
struct ExtensionList {
    data: Vec<ThemeExtension>,
}

impl ThemeSource for ZedExtensionApi {
    fn search(&self, query: &str) -> Result<Vec<ThemeExtension>> {
        let mut request = self
            .agent
            .get(format!("{API}/extensions"))
            .query("max_schema_version", MAX_SCHEMA_VERSION)
            .query("provides", "themes");
        if !query.trim().is_empty() {
            request = request.query("filter", query.trim());
        }
        let text = request
            .call()
            .context("Zed's extension API did not answer")?
            .body_mut()
            .read_to_string()?;
        Ok(serde_json::from_str::<ExtensionList>(&text)
            .context("Zed's extension API answered with something else than extensions")?
            .data)
    }

    fn download(&self, id: &str) -> Result<Vec<ThemeFile>> {
        if !is_valid_id(id) {
            bail!("{id:?} is not the ID of an extension");
        }
        let mut response = self
            .agent
            .get(format!("{API}/extensions/{id}/download"))
            .query("min_schema_version", "0")
            .query("max_schema_version", MAX_SCHEMA_VERSION)
            .call()
            .with_context(|| format!("Unable to download the extension {id}"))?;
        let reader = response
            .body_mut()
            .with_config()
            .limit(MAX_ARCHIVE_SIZE)
            .reader();
        theme_files_of_archive(reader)
    }
}

/// Reads the theme files out of an extension's archive, a gzipped tar archive with the themes in `themes/`.
pub fn theme_files_of_archive(archive: impl Read) -> Result<Vec<ThemeFile>> {
    let mut unpacked = flate2::read::GzDecoder::new(archive).take(MAX_UNPACKED_SIZE);
    let files = theme_files_of_tar(&mut unpacked);
    // At the limit, the archive seems to end, which can look like an error or like an archive with fewer files.
    if unpacked.limit() == 0 {
        bail!("The extension unpacks to more than {MAX_UNPACKED_SIZE} bytes");
    }
    files
}

fn theme_files_of_tar(archive: impl Read) -> Result<Vec<ThemeFile>> {
    let mut archive = tar::Archive::new(archive);
    let mut files = Vec::new();
    for entry in archive
        .entries()
        .context("The extension is not an archive")?
    {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() || entry.size() > MAX_THEME_FILE_SIZE {
            continue;
        }
        let path = entry.path()?.into_owned();
        let parts: Vec<Component> = path
            .components()
            .filter(|part| *part != Component::CurDir)
            .collect();
        let [Component::Normal(directory), Component::Normal(name)] = parts[..] else {
            continue;
        };
        let Some(name) = name.to_str().filter(|name| is_theme_file_name(name)) else {
            continue;
        };
        if directory != "themes" {
            continue;
        }
        if files.len() == MAX_THEME_FILES {
            bail!("The extension has more than {MAX_THEME_FILES} theme files");
        }
        let mut contents = String::new();
        entry.read_to_string(&mut contents)?;
        files.push(ThemeFile {
            name: name.to_owned(),
            contents,
        });
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    if files.is_empty() {
        bail!("The extension has no themes");
    }
    Ok(files)
}

/// Extension IDs name directories. So they must not leave the themes directory.
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn is_theme_file_name(name: &str) -> bool {
    name.ends_with(".json") && !name.starts_with('.') && !name.contains(['/', '\\'])
}

/// An installed extension, as `<id>/extension.json` in the themes directory describes it.
pub type InstalledExtension = ThemeExtension;

/// The themes directory in Lazybird's profile. Each installed extension has a directory of its own, with its themes in
/// `themes/`, as in Zed. The user's own theme files go directly in the themes directory.
#[derive(Clone, Debug)]
pub struct ThemeStore {
    directory: PathBuf,
}

impl ThemeStore {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    #[cfg(test)]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn installed(&self) -> Vec<InstalledExtension> {
        let Ok(entries) = std::fs::read_dir(&self.directory) else {
            return Vec::new();
        };
        let mut installed: Vec<InstalledExtension> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| {
                let contents = std::fs::read_to_string(entry.path().join("extension.json")).ok()?;
                serde_json::from_str(&contents).ok()
            })
            .collect();
        installed.sort_by_key(|extension| extension.name.to_lowercase());
        installed
    }

    /// Replaces the extension if it is installed already.
    pub fn install(&self, extension: &ThemeExtension, files: &[ThemeFile]) -> Result<()> {
        if !is_valid_id(&extension.id) {
            bail!("{:?} is not the ID of an extension", extension.id);
        }
        // The extension's directory appears whole or not at all. So a failed install leaves no half of one.
        let partial = self.directory.join(format!(".{}.partial", extension.id));
        if partial.exists() {
            std::fs::remove_dir_all(&partial)?;
        }
        let written = (|| -> Result<()> {
            let themes = partial.join("themes");
            std::fs::create_dir_all(&themes)
                .with_context(|| format!("Unable to create {}", themes.display()))?;
            for file in files {
                if !is_theme_file_name(&file.name) {
                    bail!("{:?} is not the name of a theme file", file.name);
                }
                std::fs::write(themes.join(&file.name), &file.contents)?;
            }
            std::fs::write(
                partial.join("extension.json"),
                serde_json::to_string_pretty(extension)?,
            )?;
            Ok(())
        })();
        if let Err(error) = written {
            std::fs::remove_dir_all(&partial).ok();
            return Err(error);
        }
        let directory = self.directory.join(&extension.id);
        if directory.exists() {
            std::fs::remove_dir_all(&directory)?;
        }
        std::fs::rename(&partial, &directory)?;
        Ok(())
    }

    pub fn uninstall(&self, id: &str) -> Result<()> {
        if !is_valid_id(id) {
            bail!("{id:?} is not the ID of an extension");
        }
        let directory = self.directory.join(id);
        std::fs::remove_dir_all(&directory)
            .with_context(|| format!("Unable to remove {}", directory.display()))
    }

    pub fn files_of(&self, id: &str) -> Result<Vec<ThemeFile>> {
        if !is_valid_id(id) {
            bail!("{id:?} is not the ID of an extension");
        }
        json_files(&self.directory.join(id).join("themes"))
            .into_iter()
            .map(|path| {
                Ok(ThemeFile {
                    name: path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default()
                        .to_owned(),
                    contents: std::fs::read_to_string(&path)?,
                })
            })
            .collect()
    }

    /// The user's own files first, so that their themes win over an extension's theme of the same name.
    pub fn theme_files(&self) -> Vec<PathBuf> {
        let mut files = json_files(&self.directory);
        for extension in self.installed() {
            files.extend(json_files(
                &self.directory.join(&extension.id).join("themes"),
            ));
        }
        files
    }
}

fn json_files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(is_theme_file_name)
        })
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::default(),
        ));
        for (path, contents) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(contents.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, path, contents.as_bytes())
                .unwrap();
        }
        let mut encoder = builder.into_inner().unwrap();
        encoder.flush().unwrap();
        encoder.finish().unwrap()
    }

    fn extension(id: &str) -> ThemeExtension {
        ThemeExtension {
            id: id.into(),
            name: "Test".into(),
            version: "1.0.0".into(),
            description: None,
            authors: Vec::new(),
            repository: None,
            download_count: 0,
        }
    }

    #[test]
    fn reads_only_the_themes_of_an_archive() {
        let files = theme_files_of_archive(
            &archive(&[
                ("./extension.toml", "id = \"test\""),
                ("./themes/b.json", "{\"b\": 1}"),
                ("./themes/a.json", "{\"a\": 1}"),
                ("./themes/notes.txt", "no"),
                ("./languages/x/config.json", "{}"),
            ])[..],
        )
        .unwrap();
        let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["a.json", "b.json"]);
        assert_eq!(files[0].contents, "{\"a\": 1}");
    }

    #[test]
    fn an_archive_without_themes_is_refused() {
        assert!(theme_files_of_archive(&archive(&[("extension.toml", "")])[..]).is_err());
        assert!(theme_files_of_archive(&b"not an archive"[..]).is_err());
    }

    fn archive_of_copies(count: usize, directory: &str, contents: &str) -> Vec<u8> {
        let paths: Vec<String> = (0..count)
            .map(|number| format!("{directory}/{number}.json"))
            .collect();
        let files: Vec<(&str, &str)> = paths.iter().map(|path| (&**path, contents)).collect();
        archive(&files)
    }

    #[test]
    fn an_archive_that_unpacks_to_too_much_is_refused() {
        let large = " ".repeat(MAX_THEME_FILE_SIZE as usize);
        // The files that are not themes count too, since skipping them takes time.
        for directory in ["themes", "languages"] {
            let archive = archive_of_copies(17, directory, &large);
            assert!(archive.len() < 1024 * 1024, "{} bytes", archive.len());
            let error = theme_files_of_archive(&archive[..]).unwrap_err();
            assert!(error.to_string().contains("unpacks to more"), "{error}");
        }
    }

    #[test]
    fn an_archive_with_too_many_themes_is_refused() {
        let most = archive_of_copies(MAX_THEME_FILES, "themes", "{}");
        assert_eq!(
            theme_files_of_archive(&most[..]).unwrap().len(),
            MAX_THEME_FILES
        );
        let too_many = archive_of_copies(MAX_THEME_FILES + 1, "themes", "{}");
        assert!(theme_files_of_archive(&too_many[..]).is_err());
    }

    #[test]
    fn installs_and_removes_an_extension() {
        let directory = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(directory.path().join("lazybird-themes"));
        std::fs::create_dir_all(store.directory()).unwrap();
        std::fs::write(store.directory().join("mine.json"), "{}").unwrap();
        let files = [ThemeFile {
            name: "test.json".into(),
            contents: "{}".into(),
        }];
        store.install(&extension("test"), &files).unwrap();
        assert_eq!(store.installed(), [extension("test")]);
        assert_eq!(store.files_of("test").unwrap(), files);
        let names: Vec<String> = store
            .theme_files()
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            ["mine.json", "test.json"],
            "the user's own file comes first"
        );

        store.uninstall("test").unwrap();
        assert_eq!(store.installed(), []);
    }

    #[test]
    fn an_extension_cannot_leave_the_themes_directory() {
        let directory = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(directory.path().to_path_buf());
        for id in ["", "..", "../x", "a/b", ".hidden"] {
            assert!(store.install(&extension(id), &[]).is_err(), "{id:?}");
            assert!(store.uninstall(id).is_err(), "{id:?}");
        }
        let file = ThemeFile {
            name: "../escape.json".into(),
            contents: "{}".into(),
        };
        assert!(store.install(&extension("ok"), &[file]).is_err());
        assert!(!directory.path().join("ok").exists());
        assert!(!directory.path().join(".ok.partial").exists());
        assert!(!directory.path().join("escape.json").exists());
    }
}
