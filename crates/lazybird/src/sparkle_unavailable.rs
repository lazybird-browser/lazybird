//! Sparkle is only for macOS. Elsewhere, `updates.rs` checks the GitHub releases itself.

#[derive(Clone)]
pub struct Sparkle;

impl Sparkle {
    pub fn start() -> Option<Self> {
        None
    }

    pub fn check_for_updates(&self) {}
}
