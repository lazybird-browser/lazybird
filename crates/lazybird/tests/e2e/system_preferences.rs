use std::process::Command;

use serde_json::json;

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title>";

/// A setting of macOS, read as the system reads it. A setting that the user never changed is false.
fn system_setting(domain: &str, key: &str) -> bool {
    let output = Command::new("defaults")
        .args(["read", domain, key])
        .output()
        .expect("defaults runs");
    String::from_utf8_lossy(&output.stdout).trim() == "1"
}

fn first_system_language() -> String {
    let output = Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .expect("defaults runs");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().trim_end_matches(',').trim_matches('"'))
        .find(|line| !line.is_empty() && *line != "(" && *line != ")")
        .expect("a language")
        .to_owned()
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn pages_follow_the_settings_of_the_system() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);

    browser.wait_for_eval(
        "String(matchMedia('(prefers-reduced-motion: reduce)').matches)",
        json!(system_setting("com.apple.universalaccess", "reduceMotion")),
    );
    browser.wait_for_eval(
        "String(matchMedia('(prefers-contrast: more)').matches)",
        json!(system_setting(
            "com.apple.universalaccess",
            "increaseContrast"
        )),
    );
    browser.wait_for_eval("navigator.languages[0]", json!(first_system_language()));
}
