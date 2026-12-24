//! What a bug report needs to know about the build and the computer, on one line.

use gpui::{App, Window};

pub fn system_info(window: &Window, cx: &App) -> String {
    // `script/bundle-macos` and `script/bundle-linux` set the commit, which tells a nightly from the release of the
    // same version.
    let build = option_env!("LAZYBIRD_COMMIT").map_or("local build", short_commit);
    let mut parts = vec![
        format!("Lazybird {} ({build})", env!("CARGO_PKG_VERSION")),
        format!(
            "Ladybird {}",
            short_commit(&crate::engine::ladybird_commit())
        ),
        operating_system(),
        std::env::consts::ARCH.to_owned(),
    ];
    let compositor = cx.compositor_name();
    if !compositor.is_empty() {
        parts.push(compositor.to_owned());
    }
    if let Some(gpu) = window.gpu_specs() {
        // Metal has no driver version of its own.
        parts.push(if cfg!(target_os = "macos") {
            gpu.device_name
        } else {
            format!(
                "{} ({} {})",
                gpu.device_name, gpu.driver_name, gpu.driver_info
            )
        });
    }
    parts.join(" | ")
}

fn short_commit(commit: &str) -> &str {
    commit.get(..10).unwrap_or(commit)
}

#[cfg(target_os = "macos")]
fn operating_system() -> String {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

    // SAFETY: The string outlives the copy that this makes of its characters.
    let version = unsafe {
        let process: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
        let version: Retained<AnyObject> = msg_send![&*process, operatingSystemVersionString];
        let utf8: *const std::ffi::c_char = msg_send![&*version, UTF8String];
        if utf8.is_null() {
            return "macOS".to_owned();
        }
        std::ffi::CStr::from_ptr(utf8)
            .to_string_lossy()
            .into_owned()
    };
    format!("macOS {}", version.trim_start_matches("Version "))
}

#[cfg(not(target_os = "macos"))]
fn operating_system() -> String {
    ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|os_release| distribution_name(&os_release))
        .unwrap_or_else(|| "Linux".to_owned())
}

#[cfg(not(target_os = "macos"))]
fn distribution_name(os_release: &str) -> Option<String> {
    let name = os_release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))?
        .trim_matches(['"', '\'']);
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::distribution_name;

    #[test]
    fn the_distribution_has_its_name_and_version() {
        assert_eq!(
            distribution_name("NAME=\"Fedora Linux\"\nPRETTY_NAME=\"Fedora Linux 45\"\n"),
            Some("Fedora Linux 45".to_owned())
        );
        assert_eq!(distribution_name("NAME=Fedora\n"), None);
    }
}
