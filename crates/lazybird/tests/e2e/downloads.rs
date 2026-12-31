use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    time::{Duration, Instant},
};

use serde_json::json;

use crate::support::{Browser, Pages};

fn download_paths(state: &serde_json::Value) -> Vec<String> {
    state["downloads"]
        .as_array()
        .map(|downloads| {
            downloads
                .iter()
                .filter(|download| download["status"] == "Completed")
                .filter_map(|download| download["path"].as_str())
                .map(|path| {
                    path.rsplit(['/', '\\'])
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
                .collect()
        })
        .unwrap_or_default()
}

const LINK: &str = "<!doctype html><title>link</title><a id=get href=/notes.txt download>Get</a>";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn ladybirds_downloads_page_lists_the_downloads() {
    let pages = Pages::serve(&[("/page.html", LINK), ("/notes.txt", "notes")]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let file = browser.home().join("Downloads/notes.txt");
    std::fs::create_dir_all(file.parent().expect("the downloads folder")).unwrap();
    browser.click_page("#get");
    let started = Instant::now();
    while !file.exists() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the download did not finish"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": "about:downloads" }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for_eval(
        "document.querySelector('.download-name')?.textContent ?? ''",
        json!("notes.txt"),
    );
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_downloads_stay_listed_until_they_are_cleared() {
    let pages = Pages::serve(&[("/page.html", LINK), ("/notes.txt", "notes")]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let mut browser = Browser::start_in_profile(&[pages.url("/page.html")], profile.path());
    std::fs::create_dir_all(browser.home().join("Downloads")).unwrap();
    browser.click_page("#get");
    let state = browser.wait_for("the download to finish", |state| {
        download_paths(state) == ["notes.txt"]
    });
    assert_eq!(state["downloads"][0]["status_text"], "5 bytes");
    browser.quit();

    let mut browser = Browser::start_in_profile(&[pages.url("/page.html")], profile.path());
    browser.wait_for("the download of the last run", |state| {
        download_paths(state) == ["notes.txt"]
    });
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": "about:downloads" }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for_eval(
        "document.querySelector('.download-name')?.textContent ?? ''",
        json!("notes.txt"),
    );
    browser.click_page("#prune-inactive-downloads");
    browser.wait_for("the download to leave the list", |state| {
        state["downloads"].as_array().is_some_and(Vec::is_empty)
    });
    browser.quit();

    // The engine sends the downloads when it becomes ready, before the page has loaded.
    let mut browser = Browser::start_in_profile(&[pages.url("/page.html")], profile.path());
    assert_eq!(download_paths(&browser.state()), Vec::<String>::new());
}

/// Serves a file of 100 MB at about 200 KB per second, until the browser hangs up. Returns its URL.
fn serve_slow_file() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the file");
    let port = listener.local_addr().expect("the port").port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let reader = BufReader::new(stream.try_clone().expect("the connection"));
                for line in reader.lines() {
                    if line.map_or(true, |line| line.is_empty()) {
                        break;
                    }
                }
                let head = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
                    Content-Disposition: attachment; filename=slow.bin\r\n\
                    Content-Length: 100000000\r\nConnection: close\r\n\r\n";
                let mut written = stream.write_all(head.as_bytes());
                while written.is_ok() {
                    written = stream.write_all(&[0; 20_000]);
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}/slow.bin")
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_running_download_has_a_speed() {
    let page = format!(
        "<!doctype html><title>link</title><a id=get href={}>Get</a>",
        serve_slow_file()
    );
    let pages = Pages::serve(&[("/page.html", &page)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    std::fs::create_dir_all(browser.home().join("Downloads")).unwrap();
    browser.click_page("#get");
    browser.wait_for("the speed of the download", |state| {
        let download = &state["downloads"][0];
        download["status"] == "InProgress"
            && download["bytes_per_second"]
                .as_u64()
                .is_some_and(|speed| (10_000..2_000_000).contains(&speed))
    });
}
