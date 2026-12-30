//! Updates to newer releases of Lazybird.
//!
//! On macOS, Sparkle does it all, with its own windows, when the app has Sparkle in it (`script/bundle-macos
//! --updates`). On Linux, the browser asks GitHub for the latest release, as `share/lazybird/update.json` beside the
//! executable says (`script/bundle-linux --updates`). An AppImage then replaces itself with the newer one and offers to
//! restart; any other package only tells the user, since its package manager or the user updates it. A pre-release on
//! GitHub is never the latest release, so only those who download it get it.
//!
//! A nightly build doesn't update. It says so in the toolbar once it is old, going by the time it was built.

use std::{
    io::{Read, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow, bail};
use gpui::{App, AppContext as _, BorrowAppContext as _, Global, SharedString, Task};
use serde::Deserialize;

use crate::hub::Hub;

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
const CHECK_INTERVAL: Duration = Duration::from_secs(12 * 60 * 60);
/// How long the result of a check the user asked for stays in the toolbar.
const RESULT_DURATION: Duration = Duration::from_secs(5);
/// The age at which a nightly build asks the user to download a newer one.
const OLD_NIGHTLY_DAYS: i64 = 14;
pub const NIGHTLY_PAGE: &str = "https://github.com/lazybird-browser/lazybird/releases/tag/nightly";
const MAX_APPIMAGE_SIZE: u64 = 2 << 30;
/// A stalled download holds back every later check. An AppImage has about 115 MB, which takes this long at 32 KB a
/// second.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// The release's page on GitHub, with its notes and downloads.
    pub page: String,
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum UpdateState {
    #[default]
    Idle,
    /// The user asked for a check, which hasn't answered yet.
    Checking,
    /// The user asked for a check, and there is no newer release.
    UpToDate,
    /// The user asked for a check, and it failed.
    Failed(SharedString),
    /// A newer release, which the user downloads or installs with the package manager.
    Available(Release),
    /// The AppImage downloads a newer release, after the user asked for a check.
    Downloading(Release),
    /// The AppImage was replaced with a newer release, which starts when the browser restarts.
    Ready(Release),
    /// This nightly build is old, and only the user can replace it.
    OldNightly { days: i64 },
}

/// Where the releases are. A test gives its own.
pub trait ReleaseSource: Send + Sync {
    fn latest(&self) -> Result<Release>;
    fn download(&self, url: &str) -> Result<Box<dyn Read + Send>>;
}

/// How the Linux build was installed, and where its updates are, from `update.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct UpdateSettings {
    repository: String,
    package: Package,
    /// The minisign key that signs the AppImages. Without it, an AppImage doesn't replace itself.
    #[serde(default)]
    public_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Package {
    AppImage,
    Deb,
    Rpm,
    Tarball,
}

enum Updater {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Sparkle(crate::sparkle::Sparkle),
    GitHub {
        settings: UpdateSettings,
        source: Arc<dyn ReleaseSource>,
        /// The AppImage that runs, which an update replaces.
        appimage: Option<PathBuf>,
    },
    Nightly {
        built_at: jiff::Timestamp,
        /// The user opened the download page, so the toolbar stays quiet until the next start.
        notice_seen: bool,
    },
}

pub struct Updates {
    updater: Updater,
    state: UpdateState,
    check: Option<Task<()>>,
    /// A new check would cancel the one that downloads, even when the user doesn't see the download.
    downloading: bool,
    _schedule: Option<Task<()>>,
}

impl Global for Updates {}

impl Updates {
    /// Starts Sparkle, or the checks of the GitHub releases, when the build has updates.
    pub fn init(cx: &mut App) {
        if let Some(built_at) = option_env!("LAZYBIRD_NIGHTLY_BUILT_AT") {
            match built_at.parse() {
                Ok(built_at) => Self::init_nightly(built_at, cx),
                Err(error) => log::error!("Ignoring the build time {built_at:?}: {error}"),
            }
            return;
        }
        if let Some(sparkle) = crate::sparkle::Sparkle::start() {
            cx.set_global(Self::new(Updater::Sparkle(sparkle)));
            return;
        }
        let Some(settings) = settings_of_installation() else {
            return;
        };
        let appimage = (settings.package == Package::AppImage)
            .then(|| {
                appimage_of(
                    &std::env::current_exe().ok()?,
                    &PathBuf::from(std::env::var_os("APPDIR")?),
                    PathBuf::from(std::env::var_os("APPIMAGE")?),
                )
            })
            .flatten();
        let source = Arc::new(GitHubReleases::new(&settings.repository));
        cx.set_global(Self::new(Updater::GitHub {
            settings,
            source,
            appimage,
        }));
        let schedule = cx.spawn(async |cx| {
            cx.background_executor().timer(FIRST_CHECK_DELAY).await;
            loop {
                cx.update(|cx| Self::start_check(false, cx));
                cx.background_executor().timer(CHECK_INTERVAL).await;
            }
        });
        cx.update_global(|updates: &mut Self, _| updates._schedule = Some(schedule));
    }

    pub fn init_nightly(built_at: jiff::Timestamp, cx: &mut App) {
        cx.set_global(Self::new(Updater::Nightly {
            built_at,
            notice_seen: false,
        }));
        let schedule = cx.spawn(async |cx| {
            cx.background_executor().timer(FIRST_CHECK_DELAY).await;
            loop {
                cx.update(Self::check_nightly_age);
                cx.background_executor().timer(CHECK_INTERVAL).await;
            }
        });
        cx.update_global(|updates: &mut Self, _| updates._schedule = Some(schedule));
    }

    fn check_nightly_age(cx: &mut App) {
        let Updater::Nightly {
            built_at,
            notice_seen: false,
        } = cx.global::<Self>().updater
        else {
            return;
        };
        let days = jiff::Timestamp::now().duration_since(built_at).as_hours() / 24;
        if days >= OLD_NIGHTLY_DAYS {
            Self::set_state(UpdateState::OldNightly { days }, cx);
        }
    }

    #[cfg(test)]
    pub fn init_for_test(
        package: &str,
        appimage: Option<PathBuf>,
        public_key: Option<String>,
        source: Arc<dyn ReleaseSource>,
        cx: &mut App,
    ) {
        let settings = UpdateSettings {
            repository: "lazybird-browser/lazybird".into(),
            package: serde_json::from_value(serde_json::Value::String(package.into()))
                .expect("a known package"),
            public_key,
        };
        cx.set_global(Self::new(Updater::GitHub {
            settings,
            source,
            appimage,
        }));
    }

    fn new(updater: Updater) -> Self {
        Self {
            updater,
            state: UpdateState::Idle,
            check: None,
            downloading: false,
            _schedule: None,
        }
    }

    pub fn can_check(cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|updates| !matches!(updates.updater, Updater::Nightly { .. }))
    }

    pub fn state(cx: &App) -> UpdateState {
        cx.try_global::<Self>()
            .map(|updates| updates.state.clone())
            .unwrap_or_default()
    }

    /// The user asked to check now.
    pub fn check(cx: &mut App) {
        let Some(updates) = cx.try_global::<Self>() else {
            return;
        };
        if let Updater::Sparkle(sparkle) = &updates.updater {
            // Sparkle opens its window, which a menu's action must not do while GPUI handles AppKit's callback.
            let sparkle = sparkle.clone();
            cx.spawn(async move |_| sparkle.check_for_updates())
                .detach();
            return;
        }
        Self::start_check(true, cx);
    }

    /// The user saw the release that is available. The toolbar stops showing it, also after a restart. The notice of an
    /// old nightly build comes back after a restart, since the build is still old.
    pub fn dismiss(cx: &mut App) {
        if let UpdateState::OldNightly { .. } = Self::state(cx) {
            cx.update_global(|updates: &mut Self, _| {
                if let Updater::Nightly { notice_seen, .. } = &mut updates.updater {
                    *notice_seen = true;
                }
            });
            Self::set_state(UpdateState::Idle, cx);
            return;
        }
        let UpdateState::Available(release) = Self::state(cx) else {
            return;
        };
        let ui_state = Hub::global(cx).ui_state();
        ui_state.borrow_mut().dismissed_update = Some(release.version);
        let state = ui_state.borrow().clone();
        cx.background_spawn(async move { state.save() }).detach();
        Self::set_state(UpdateState::Idle, cx);
    }

    /// Quits, and starts the AppImage again once this process ended, which is then the newer release.
    pub fn restart(cx: &mut App) {
        // The new process waits for this one to end, so it starts only when nothing can keep this one open.
        Hub::ask_to_quit(Self::restart_now, cx);
    }

    fn restart_now(cx: &mut App) {
        let Some(Updater::GitHub {
            appimage: Some(appimage),
            ..
        }) = cx.try_global::<Self>().map(|updates| &updates.updater)
        else {
            return;
        };
        // Both processes would use the profile at once if the new one started before this one ended.
        let started = std::process::Command::new("sh")
            .args([
                "-c",
                r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2""#,
                "sh",
            ])
            .arg(std::process::id().to_string())
            .arg(appimage)
            .env(crate::hub::RESTORE_SESSION_VARIABLE, "1")
            .spawn();
        match started {
            Ok(_) => cx.quit(),
            Err(error) => log::error!("Unable to restart Lazybird: {error}"),
        }
    }

    fn start_check(asked: bool, cx: &mut App) {
        let Some(updates) = cx.try_global::<Self>() else {
            return;
        };
        let Updater::GitHub {
            settings,
            source,
            appimage,
        } = &updates.updater
        else {
            return;
        };
        if updates.downloading || matches!(updates.state, UpdateState::Ready(_)) {
            return;
        }
        let source = source.clone();
        let installer = appimage
            .clone()
            .zip(settings.public_key.clone())
            .filter(|_| settings.package == Package::AppImage);
        let dismissed = Hub::global(cx).ui_state().borrow().dismissed_update.clone();
        let task = cx.spawn(async move |cx| {
            if asked {
                cx.update(|cx| Self::set_state(UpdateState::Checking, cx));
            }
            let latest = cx
                .background_spawn({
                    let source = source.clone();
                    async move { source.latest() }
                })
                .await;
            let release = match latest {
                Ok(release) if is_newer(&release.version, env!("CARGO_PKG_VERSION")) => release,
                Ok(_) => {
                    Self::show_result(asked, UpdateState::UpToDate, cx).await;
                    return;
                }
                Err(error) => {
                    log::warn!("Unable to check for updates: {error:#}");
                    let message = format!("{error:#}").into();
                    Self::show_result(asked, UpdateState::Failed(message), cx).await;
                    return;
                }
            };
            let Some((appimage, public_key)) = installer else {
                if asked || dismissed.as_deref() != Some(&release.version) {
                    cx.update(|cx| Self::set_state(UpdateState::Available(release), cx));
                } else {
                    cx.update(|cx| Self::set_state(UpdateState::Idle, cx));
                }
                return;
            };
            cx.update(|cx| {
                let state = if asked {
                    UpdateState::Downloading(release.clone())
                } else {
                    UpdateState::Idle
                };
                Self::set_state(state, cx);
                cx.update_global(|updates: &mut Self, _| updates.downloading = true);
            });
            let installed = cx
                .background_spawn({
                    let release = release.clone();
                    async move { replace_appimage(&*source, &release, &appimage, &public_key) }
                })
                .await;
            let state = match installed {
                Ok(()) => UpdateState::Ready(release),
                Err(error) => {
                    log::error!("Unable to update the AppImage: {error:#}");
                    UpdateState::Available(release)
                }
            };
            cx.update(|cx| {
                cx.update_global(|updates: &mut Self, _| updates.downloading = false);
                Self::set_state(state, cx);
            });
        });
        cx.update_global(|updates: &mut Self, _| updates.check = Some(task));
    }

    /// Shows the result of a check that the user asked for, for a while. An automatic check shows nothing.
    async fn show_result(asked: bool, result: UpdateState, cx: &mut gpui::AsyncApp) {
        if !asked {
            cx.update(|cx| Self::set_state(UpdateState::Idle, cx));
            return;
        }
        cx.update(|cx| Self::set_state(result.clone(), cx));
        cx.background_executor().timer(RESULT_DURATION).await;
        cx.update(|cx| {
            if Self::state(cx) == result {
                Self::set_state(UpdateState::Idle, cx);
            }
        });
    }

    fn set_state(state: UpdateState, cx: &mut App) {
        if !cx.has_global::<Self>() || Self::state(cx) == state {
            return;
        }
        cx.update_global(|updates: &mut Self, _| updates.state = state);
        for handle in Hub::global(cx).handles() {
            handle.update(cx, |_, _, cx| cx.notify()).ok();
        }
    }
}

/// The AppImage that the executable runs from: `appimage`, if the executable is in `mount`, where that AppImage is
/// mounted. Otherwise, the two come from another AppImage that started Lazybird, such as a terminal.
fn appimage_of(executable: &Path, mount: &Path, appimage: PathBuf) -> Option<PathBuf> {
    let is_inside = executable
        .canonicalize()
        .ok()?
        .starts_with(mount.canonicalize().ok()?);
    is_inside.then_some(appimage)
}

/// The settings that `script/bundle-linux --updates` puts beside the executable, in `../share/lazybird`.
fn settings_of_installation() -> Option<UpdateSettings> {
    let executable = std::env::current_exe().ok()?;
    let path = executable
        .parent()?
        .parent()?
        .join("share/lazybird/update.json");
    let contents = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&contents)
        .inspect_err(|error| log::error!("Ignoring {}: {error}", path.display()))
        .ok()
}

/// Whether a version such as `2027.1.0` comes after another: the year, the week and the number of the release in it.
pub fn is_newer(version: &str, than: &str) -> bool {
    match (parse_version(version), parse_version(than)) {
        (Some(version), Some(than)) => version > than,
        _ => false,
    }
}

fn parse_version(version: &str) -> Option<Vec<u64>> {
    version
        .strip_prefix('v')
        .unwrap_or(version)
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}

/// Downloads the AppImage of the release, checks its signature, and puts it in place of the one at `appimage`.
fn replace_appimage(
    source: &dyn ReleaseSource,
    release: &Release,
    appimage: &Path,
    public_key: &str,
) -> Result<()> {
    let name = format!(
        "Lazybird-{}-linux-{}.AppImage",
        release.version,
        std::env::consts::ARCH
    );
    let url_of = |name: &str| {
        release
            .assets
            .iter()
            .find(|asset| asset.name == name)
            .map(|asset| asset.browser_download_url.clone())
            .ok_or_else(|| anyhow!("The release {} has no {name}", release.version))
    };
    let mut signature = String::new();
    source
        .download(&url_of(&format!("{name}.minisig"))?)?
        .take(64 * 1024)
        .read_to_string(&mut signature)?;
    let signature = minisign_verify::Signature::decode(&signature)
        .map_err(|error| anyhow!("The signature of {name} is not one: {error}"))?;
    // The release workflow signs each AppImage with its name, so an older one can't pass for this one.
    if signature.trusted_comment() != name {
        bail!(
            "The signature is for {:?}, not for {name}",
            signature.trusted_comment()
        );
    }
    let public_key = minisign_verify::PublicKey::from_base64(public_key)
        .map_err(|error| anyhow!("The update key is not a minisign key: {error}"))?;
    let mut verifier = public_key
        .verify_stream(&signature)
        .map_err(|error| anyhow!("The signature of {name} is not from the update key: {error}"))?;

    let file_name = appimage
        .file_name()
        .context("The AppImage has no file name")?
        .to_string_lossy();
    // In the same folder, the downloaded file replaces the AppImage at once, by a rename.
    let partial = appimage.with_file_name(format!(".{file_name}.update"));
    let result = (|| {
        let mut file = std::fs::File::create(&partial)
            .with_context(|| format!("Unable to write in {}", partial.display()))?;
        let mut body = source.download(&url_of(&name)?)?.take(MAX_APPIMAGE_SIZE);
        let mut buffer = vec![0; 1 << 16];
        loop {
            let read = body.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            verifier.update(&buffer[..read]);
            file.write_all(&buffer[..read])?;
        }
        verifier
            .finalize()
            .map_err(|error| anyhow!("{name} doesn't match its signature: {error}"))?;
        file.sync_all()?;
        set_executable(&partial)?;
        std::fs::rename(&partial, appimage)
            .with_context(|| format!("Unable to replace {}", appimage.display()))
    })();
    if result.is_err() {
        std::fs::remove_file(&partial).ok();
    }
    result
}

/// Only a Linux build replaces an AppImage.
#[cfg(not(unix))]
fn set_executable(_: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    Ok(std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(0o755),
    )?)
}

struct GitHubReleases {
    latest_url: String,
    /// For the small answers of GitHub's API.
    api: ureq::Agent,
    /// For the AppImages, which take longer than an answer of the API should.
    downloads: ureq::Agent,
}

impl GitHubReleases {
    fn new(repository: &str) -> Self {
        let user_agent = format!("Lazybird/{}", env!("CARGO_PKG_VERSION"));
        Self {
            latest_url: format!("https://api.github.com/repos/{repository}/releases/latest"),
            api: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(30)))
                .user_agent(&user_agent)
                .build()
                .into(),
            downloads: ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(30)))
                .timeout_recv_response(Some(Duration::from_secs(30)))
                .timeout_recv_body(Some(DOWNLOAD_TIMEOUT))
                .user_agent(&user_agent)
                .build()
                .into(),
        }
    }
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    assets: Vec<Asset>,
}

impl ReleaseSource for GitHubReleases {
    fn latest(&self) -> Result<Release> {
        let text = self
            .api
            .get(&self.latest_url)
            .header("Accept", "application/vnd.github+json")
            .call()
            .context("GitHub did not answer")?
            .body_mut()
            .read_to_string()?;
        let release: GitHubRelease = serde_json::from_str(&text)
            .context("GitHub answered with something else than a release")?;
        Ok(Release {
            version: release
                .tag_name
                .strip_prefix('v')
                .unwrap_or(&release.tag_name)
                .to_owned(),
            page: release.html_url,
            assets: release.assets,
        })
    }

    fn download(&self, url: &str) -> Result<Box<dyn Read + Send>> {
        let response = self
            .downloads
            .get(url)
            .call()
            .with_context(|| format!("Unable to download {url}"))?;
        Ok(Box::new(
            response
                .into_body()
                .into_with_config()
                .limit(MAX_APPIMAGE_SIZE)
                .reader(),
        ))
    }
}

#[cfg(test)]
pub mod test_support {
    use std::{collections::HashMap, io::Read};

    use anyhow::{Result, anyhow};
    use parking_lot::Mutex;

    use super::{Asset, Release, ReleaseSource};

    /// A release source with one release and the files of its assets.
    #[derive(Default)]
    pub struct FakeReleases {
        pub latest: Mutex<Option<Release>>,
        pub files: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl FakeReleases {
        pub fn with_release(version: &str, files: &[(&str, Vec<u8>)]) -> Self {
            let assets = files
                .iter()
                .map(|(name, _)| Asset {
                    name: (*name).to_owned(),
                    browser_download_url: format!("https://example.com/{name}"),
                })
                .collect();
            Self {
                latest: Mutex::new(Some(Release {
                    version: version.to_owned(),
                    page: format!("https://example.com/releases/v{version}"),
                    assets,
                })),
                files: Mutex::new(
                    files
                        .iter()
                        .map(|(name, contents)| {
                            (format!("https://example.com/{name}"), contents.clone())
                        })
                        .collect(),
                ),
            }
        }
    }

    impl ReleaseSource for FakeReleases {
        fn latest(&self) -> Result<Release> {
            self.latest
                .lock()
                .clone()
                .ok_or_else(|| anyhow!("GitHub did not answer"))
        }

        fn download(&self, url: &str) -> Result<Box<dyn Read + Send>> {
            let contents = self
                .files
                .lock()
                .get(url)
                .cloned()
                .ok_or_else(|| anyhow!("No file at {url}"))?;
            Ok(Box::new(std::io::Cursor::new(contents)))
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::{test_support::FakeReleases, *};

    #[test]
    fn versions_compare_by_year_week_and_number() {
        assert!(is_newer("2026.53.1", "2026.53.0"));
        assert!(is_newer("2027.1.0", "2026.53.1"));
        assert!(is_newer("v2027.1.0", "2026.53.1"));
        assert!(!is_newer("2026.53.0", "2026.53.0"));
        assert!(!is_newer("2026.9.0", "2026.53.0"));
        assert!(!is_newer("nightly", "2026.53.0"));
        assert!(!is_newer("2027.1.0-rc.1", "2026.53.0"));
    }

    #[test]
    fn the_settings_of_an_installation() {
        let settings: UpdateSettings = serde_json::from_str(
            r#"{"repository": "lazybird-browser/lazybird", "package": "appimage", "public_key": "RW"}"#,
        )
        .unwrap();
        assert_eq!(settings.package, Package::AppImage);
        assert_eq!(settings.public_key.as_deref(), Some("RW"));
        let settings: UpdateSettings = serde_json::from_str(
            r#"{"repository": "lazybird-browser/lazybird", "package": "deb"}"#,
        )
        .unwrap();
        assert_eq!(settings.package, Package::Deb);
        assert_eq!(settings.public_key, None);
    }

    #[test]
    fn an_appimage_that_started_lazybird_is_not_lazybirds_own() {
        let directory = tempfile::tempdir().unwrap();
        let mount = directory.path().join("mount");
        let elsewhere = directory.path().join("mount-of-lazybird");
        for root in [&mount, &elsewhere] {
            std::fs::create_dir_all(root.join("bin")).unwrap();
            std::fs::write(root.join("bin/lazybird"), "").unwrap();
        }
        let appimage = PathBuf::from("/home/user/App.AppImage");
        let appimage_of = |executable: PathBuf, mount: &Path| {
            super::appimage_of(&executable, mount, appimage.clone())
        };

        assert_eq!(
            appimage_of(mount.join("bin/lazybird"), &mount),
            Some(appimage.clone())
        );
        assert_eq!(appimage_of(elsewhere.join("bin/lazybird"), &mount), None);
        assert_eq!(appimage_of(mount.join("bin/lazybird"), Path::new("")), None);

        // The AppRun of an AppImage is a link, and so can the mount point be.
        #[cfg(unix)]
        {
            let link = directory.path().join("link");
            std::os::unix::fs::symlink(&mount, &link).unwrap();
            assert_eq!(
                appimage_of(mount.join("bin/lazybird"), &link),
                Some(appimage.clone())
            );
        }
    }

    /// A test key, as `minisign -G -W` makes, and its signatures of the AppImage `new`, as `minisign -S -t <name>` makes.
    pub const PUBLIC_KEY: &str = "RWRd5U6QyLAHsHBn/N6JPlz2t28I0FqChId3Cu6PCvOIcorl/rUhgZTY";
    const SIGNATURE_AARCH64: &str = "untrusted comment: signature from minisign secret key\nRURd5U6QyLAHsBJqKkNiB99sQ//rN8tJQkKlwEzio3B7AwiBbryGJm1g8tPOeLcWicMCPipWdYi7gghGun2KTm/uOg256uyhOQE=\ntrusted comment: Lazybird-2099.1.0-linux-aarch64.AppImage\nLQ/zdJjjDy2rY6t477e1w9wv4UAOCmpGbyoLCutnSG2gGXMtskpy7nQZAbfMi6bODJwKSo5eTNga2mEU69mlDQ==\n";
    const SIGNATURE_X86_64: &str = "untrusted comment: signature from minisign secret key\nRURd5U6QyLAHsBJqKkNiB99sQ//rN8tJQkKlwEzio3B7AwiBbryGJm1g8tPOeLcWicMCPipWdYi7gghGun2KTm/uOg256uyhOQE=\ntrusted comment: Lazybird-2099.1.0-linux-x86_64.AppImage\n1k+G9t4s6/IrWYIDUzSkaoRTsaje7RYLtWBAGzxVFWLmMTlO4MWuxpw3YxJhp5yVAZnb35LLofZZJ/H46LMGCg==\n";
    /// The same AppImage, signed as an older release.
    const SIGNATURE_OF_OLDER_RELEASE: &str = "untrusted comment: signature from minisign secret key\nRURd5U6QyLAHsBJqKkNiB99sQ//rN8tJQkKlwEzio3B7AwiBbryGJm1g8tPOeLcWicMCPipWdYi7gghGun2KTm/uOg256uyhOQE=\ntrusted comment: Lazybird-2026.12.0-linux-x86_64.AppImage\n8fKYBnup7bTV5EhydMyy9mCJ4cQlR/tf6/K/o4sFJXqBbumcBus19RSNjfgIw6RCSK62rjF5paYln7MXpn2fDQ==\n";

    pub fn signed_release() -> FakeReleases {
        let signature = if std::env::consts::ARCH == "aarch64" {
            SIGNATURE_AARCH64
        } else {
            SIGNATURE_X86_64
        };
        release_with(b"new", signature)
    }

    pub fn release_with(contents: &[u8], signature: &str) -> FakeReleases {
        let name = format!(
            "Lazybird-2099.1.0-linux-{}.AppImage",
            std::env::consts::ARCH
        );
        FakeReleases::with_release(
            "2099.1.0",
            &[
                (&name, contents.to_vec()),
                (&format!("{name}.minisig"), signature.as_bytes().to_vec()),
            ],
        )
    }

    fn try_replace(source: &FakeReleases) -> (Result<()>, Vec<u8>, usize) {
        let directory = tempfile::tempdir().unwrap();
        let appimage = directory.path().join("Lazybird.AppImage");
        std::fs::write(&appimage, b"old").unwrap();
        let release = source.latest().unwrap();
        let result = replace_appimage(source, &release, &appimage, PUBLIC_KEY);
        let files = std::fs::read_dir(directory.path()).unwrap().count();
        (result, std::fs::read(&appimage).unwrap(), files)
    }

    #[test]
    fn an_appimage_replaces_itself_with_a_signed_newer_one() {
        let (result, contents, files) = try_replace(&signed_release());
        result.unwrap();
        assert_eq!(contents, b"new");
        assert_eq!(files, 1);
    }

    #[test]
    fn an_appimage_without_a_valid_signature_stays() {
        for source in [
            release_with(b"new", "not a signature"),
            release_with(b"changed", SIGNATURE_X86_64),
            release_with(b"new", SIGNATURE_OF_OLDER_RELEASE),
        ] {
            let (result, contents, files) = try_replace(&source);
            assert!(result.is_err());
            assert_eq!(contents, b"old");
            assert_eq!(files, 1, "the partial download is removed");
        }
    }
}
