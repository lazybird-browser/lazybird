//! Only macOS has a standard About panel.

pub fn show(version: &str, ladybird_commit: &str) {
    log::info!("Lazybird {version}, built on Ladybird {ladybird_commit}");
}
