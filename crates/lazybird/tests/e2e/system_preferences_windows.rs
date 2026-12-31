use std::process::Command;

use serde_json::json;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SystemParametersInfoW,
};

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title>";

fn animations() -> bool {
    let mut shown: i32 = 1;
    // SAFETY: This setting is a BOOL, which outlives the call.
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut shown).cast(), 0);
    }
    shown != 0
}

/// Changes the setting as the Settings app does. Windows tells the other windows only of a change that it saves for the user.
fn set_animations(shown: bool) {
    // SAFETY: Windows takes the value of this setting in place of the pointer.
    let done = unsafe {
        SystemParametersInfoW(
            SPI_SETCLIENTAREAANIMATION,
            0,
            shown as usize as *mut _,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    assert_ne!(done, 0, "Windows didn't change the setting");
}

/// Puts the user's setting back, also when the test fails.
struct Animations(bool);

impl Drop for Animations {
    fn drop(&mut self) {
        set_animations(self.0);
    }
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn pages_follow_the_settings_of_the_system() {
    const REDUCED_MOTION: &str = "String(matchMedia('(prefers-reduced-motion: reduce)').matches)";
    let before = Animations(animations());
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);

    browser.wait_for_eval(REDUCED_MOTION, json!(!before.0));
    set_animations(!before.0);
    assert_eq!(animations(), !before.0, "Windows didn't keep the setting");
    browser.wait_for_eval(REDUCED_MOTION, json!(before.0));

    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", "(Get-UICulture).Name"])
        .output()
        .expect("PowerShell runs");
    let language = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    browser.wait_for_eval("navigator.languages[0]", json!(language));
}
