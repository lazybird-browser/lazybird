use std::collections::HashMap;

use super::TabId;

/// The keys whose press each page got, and whose release it still has to get.
#[derive(Default)]
pub(super) struct HeldKeys(HashMap<TabId, Vec<String>>);

impl HeldKeys {
    pub fn press(&mut self, tab: TabId, key: &str) {
        let keys = self.0.entry(tab).or_default();
        if !keys.iter().any(|held| held == key) {
            keys.push(key.to_owned());
        }
    }

    /// Whether the page got the press of the key.
    pub fn release(&mut self, tab: TabId, key: &str) -> bool {
        let Some(keys) = self.0.get_mut(&tab) else {
            return false;
        };
        // The name of a key that types depends on the modifiers and the layout. When Shift goes up first, the press is
        // `!` and the release is `1`. A page that misses a release takes the key as held, which is worse than a
        // release too many. So such a release counts as that of any key that types.
        let held = keys.iter().position(|held| held == key).or_else(|| {
            (!has_fixed_name(key))
                .then(|| keys.iter().position(|held| !has_fixed_name(held)))
                .flatten()
        });
        held.map(|index| keys.remove(index)).is_some()
    }

    pub fn forget(&mut self, tab: TabId) {
        self.0.remove(&tab);
    }
}

/// Whether the key has the same name with every modifier and layout.
fn has_fixed_name(key: &str) -> bool {
    matches!(
        key,
        "enter"
            | "tab"
            | "space"
            | "backspace"
            | "escape"
            | "delete"
            | "insert"
            | "left"
            | "right"
            | "up"
            | "down"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
    ) || key
        .strip_prefix('f')
        .is_some_and(|number| number.parse::<u8>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: TabId = 1;

    #[test]
    fn a_release_needs_a_press_that_the_page_got() {
        let mut keys = HeldKeys::default();
        assert!(!keys.release(TAB, "escape"));
        keys.press(TAB, "escape");
        keys.press(TAB, "escape");
        assert!(!keys.release(TAB + 1, "escape"), "another page got it");
        assert!(keys.release(TAB, "escape"));
        assert!(!keys.release(TAB, "escape"), "a held key is released once");
    }

    #[test]
    fn a_key_that_types_can_have_another_name_when_it_is_released() {
        let mut keys = HeldKeys::default();
        keys.press(TAB, "!");
        assert!(!keys.release(TAB, "escape"));
        assert!(keys.release(TAB, "1"));
        assert!(!keys.release(TAB, "1"));

        keys.press(TAB, "f5");
        assert!(!keys.release(TAB, "f"), "F5 types nothing");
    }
}
