use std::process::Command;

use serde_json::json;

use crate::support::Browser;

fn default_program(kind: &str) -> String {
    let output = Command::new("reg")
        .args(["query", kind, "/ve"])
        .output()
        .expect("reg runs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_settings_register_the_browser_with_windows() {
    let mut browser = Browser::start(&["about:settings".to_owned()]);
    browser.wait_for_eval(
        "String(document.querySelector('#default-browser-group').classList.contains('hidden'))",
        json!("false"),
    );
    // The rest registers the build under test for the user, and opens the Settings app.
    if std::env::var_os("CI").is_none() {
        return;
    }

    browser.eval("document.querySelector('#make-default-browser').click()");
    let program = env!("CARGO_BIN_EXE_lazybird").to_lowercase();
    browser.wait_for("Windows to know the browser", |_| {
        default_program(r"HKCU\Software\Classes\LazybirdHTML\shell\open\command")
            .to_lowercase()
            .contains(&program)
            && default_program(r"HKCU\Software\Clients\StartMenuInternet\Lazybird")
                .contains("Lazybird")
    });
    // The Settings app would keep the focus from the next test's browser.
    Command::new("taskkill")
        .args(["/F", "/IM", "SystemSettings.exe"])
        .status()
        .ok();
}
