//! What a bug report needs to know about the build and the computer, on one line, and the name of the computer.

use gpui::{App, Window};

pub fn system_info(window: &Window, cx: &App) -> String {
    // The scripts that make the bundles set the commit, which tells a nightly from the release of the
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

/// The name that the user gave the computer in its system.
#[cfg(target_os = "macos")]
pub fn computer_name() -> Option<String> {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

    // SAFETY: `localizedName` is a string, or nil when the computer has no name.
    let name = unsafe {
        let host: Retained<AnyObject> = msg_send![class!(NSHost), currentHost];
        let name: Option<Retained<AnyObject>> = msg_send![&*host, localizedName];
        text_of(&*name?)
    };
    name.filter(|name| !name.trim().is_empty())
}

#[cfg(windows)]
pub fn computer_name() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|name| !name.is_empty())
}

#[cfg(target_os = "linux")]
pub fn computer_name() -> Option<String> {
    let pretty_name = std::fs::read_to_string("/etc/machine-info")
        .ok()
        .and_then(|machine_info| value_of("PRETTY_HOSTNAME", &machine_info));
    pretty_name.or_else(|| {
        let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_owned())
    })
}

/// # Safety
///
/// `string` must be an `NSString`.
#[cfg(target_os = "macos")]
unsafe fn text_of(string: &objc2::runtime::AnyObject) -> Option<String> {
    // SAFETY: The string outlives the copy that this makes of its characters.
    unsafe {
        let utf8: *const std::ffi::c_char = objc2::msg_send![string, UTF8String];
        (!utf8.is_null()).then(|| {
            std::ffi::CStr::from_ptr(utf8)
                .to_string_lossy()
                .into_owned()
        })
    }
}

#[cfg(target_os = "macos")]
fn operating_system() -> String {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

    // SAFETY: `operatingSystemVersionString` is a string.
    let version = unsafe {
        let process: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
        let version: Retained<AnyObject> = msg_send![&*process, operatingSystemVersionString];
        text_of(&version)
    };
    match version {
        Some(version) => format!("macOS {}", version.trim_start_matches("Version ")),
        None => "macOS".to_owned(),
    }
}

#[cfg(windows)]
fn operating_system() -> String {
    /// Windows 11 still calls itself version 10.
    const FIRST_BUILD_OF_WINDOWS_11: u32 = 22000;
    let build = windows_version::OsVersion::current().build;
    let name = if build >= FIRST_BUILD_OF_WINDOWS_11 {
        11
    } else {
        10
    };
    format!("Windows {name} (build {build})")
}

#[cfg(target_os = "linux")]
fn operating_system() -> String {
    ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|os_release| value_of("PRETTY_NAME", &os_release))
        .unwrap_or_else(|| "Linux".to_owned())
}

#[cfg(target_os = "linux")]
fn value_of(name: &str, assignments: &str) -> Option<String> {
    let value = assignments
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))?
        .trim_matches(['"', '\'']);
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::value_of;

    #[test]
    fn the_distribution_has_its_name_and_version() {
        assert_eq!(
            value_of(
                "PRETTY_NAME",
                "NAME=\"Fedora Linux\"\nPRETTY_NAME=\"Fedora Linux 45\"\n"
            ),
            Some("Fedora Linux 45".to_owned())
        );
        assert_eq!(value_of("PRETTY_NAME", "NAME=Fedora\n"), None);
    }
}
