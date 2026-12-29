use std::{
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::TcpListener,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::support::{Browser, Pages};

/// A visit syncs once it is 10 seconds old.
const SYNC_TIMEOUT: Duration = Duration::from_secs(40);

const HISTORY: &str = "[...document.querySelectorAll('.entry-title')].map(title => title.textContent).filter(title => title.startsWith('page')).sort().join()";
const BOOKMARKS: &str =
    "[...document.querySelectorAll('.row .title')].map(title => title.textContent).join()";

/// Returns the URL of a server with the API of Lazybird Sync and one account, which takes any token. To test with the
/// real server, set `LAZYBIRD_SYNC_URL` to its URL.
fn serve_sync() -> String {
    if let Ok(url) = std::env::var("LAZYBIRD_SYNC_URL") {
        return url;
    }
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut cursor = 0;
        let mut records: Vec<(i64, Value)> = Vec::new();
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.expect("a connection"));
            let mut line = String::new();
            reader.read_line(&mut line).ok();
            let request = line.clone();
            let mut length = 0;
            while reader.read_line(&mut line).is_ok_and(|length| length > 2) {
                let header = line.rsplit('\n').nth(1).unwrap_or_default();
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).ok();

            let mut status = "200 OK";
            let mut answer = json!({});
            if request.starts_with("GET /v1/changes?since=") {
                let since: i64 = request
                    .split(['=', ' '])
                    .nth(2)
                    .and_then(|since| since.parse().ok())
                    .unwrap();
                let changed = records.iter().filter(|(seq, _)| *seq > since);
                answer = json!({
                    "records": changed.map(|(_, record)| record).collect::<Vec<_>>(),
                    "cursor": cursor,
                    "latest": cursor,
                    "history_retention_days": 0,
                });
            } else if request.starts_with("POST /v1/changes") {
                let push: Value = serde_json::from_slice(&body).unwrap();
                if push["cursor"] == cursor {
                    for record in push["records"].as_array().unwrap() {
                        cursor += 1;
                        records.retain(|(_, other)| other["id"] != record["id"]);
                        records.push((cursor, record.clone()));
                    }
                    answer = json!({ "cursor": cursor });
                } else {
                    status = "409 Conflict";
                }
            }
            let answer = answer.to_string();
            write!(
                reader.get_mut(),
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            )
            .ok();
        }
    });
    url
}

fn connect(browser: &mut Browser, address: &str) -> String {
    browser.action("lazybird::ShowSync");
    browser.request(json!({ "op": "type", "text": address }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    let state = browser.wait_for("the first sync", |state| {
        state["sync"]["has_synced"] == true
    });
    browser.request(json!({ "op": "key", "keys": "escape" }));
    state["sync"]["code"].as_str().unwrap().to_owned()
}

fn open(browser: &mut Browser, url: &str) {
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": url }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for(url, |state| {
        state["tabs"][0]["url"] == url && state["tabs"][0]["loading"] == false
    });
}

/// Syncs both browsers and loads their pages again, until the script gives the value in both.
fn sync_until(mut browsers: [&mut Browser; 2], script: &str, value: &str) {
    let started = Instant::now();
    loop {
        let now = browsers.each_mut().map(|browser| {
            // The dialog syncs when it opens.
            browser.action("lazybird::ShowSync");
            browser.wait_for("the sync", |state| state["sync"]["state"] == "Idle");
            browser.request(json!({ "op": "key", "keys": "escape" }));
            browser.eval("window.isBeforeReload = true; location.reload(); ''");
            browser.wait_for_eval("String(window.isBeforeReload)", json!("undefined"));
            std::thread::sleep(Duration::from_millis(500));
            browser.eval(script)
        });
        if now.iter().all(|now| now == value) {
            return;
        }
        assert!(
            started.elapsed() < SYNC_TIMEOUT,
            "{script} gave {now:?} and not {value:?}"
        );
    }
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn two_browsers_sync_their_bookmarks_and_history() {
    let server = serve_sync();
    let pages = Pages::serve(&[
        ("/1.html", "<!doctype html><title>page 1</title>"),
        ("/2.html", "<!doctype html><title>page 2</title>"),
    ]);
    let mut first = Browser::start(&[pages.url("/1.html")]);
    first.request(json!({ "op": "key", "keys": "secondary-d" }));
    let code = connect(&mut first, &server);
    let mut second = Browser::start(&[pages.url("/2.html")]);
    second.request(json!({ "op": "key", "keys": "secondary-d" }));
    assert_eq!(connect(&mut second, &code), code);

    // Both sides get what the other had, with the same order of the bookmarks.
    open(&mut first, "about:bookmarks");
    open(&mut second, "about:bookmarks");
    sync_until([&mut first, &mut second], BOOKMARKS, "page 2,page 1");
    first.eval("document.querySelector('#new-folder-button').click()");
    first.wait_for("the name of the folder", |state| {
        state["bookmark_editor"] == true
    });
    first.request(json!({ "op": "type", "text": "Folder" }));
    first.request(json!({ "op": "key", "keys": "enter" }));
    first.wait_for_eval(BOOKMARKS, json!("page 2,page 1,Folder"));
    sync_until([&mut first, &mut second], BOOKMARKS, "page 2,page 1,Folder");

    open(&mut first, "about:history");
    open(&mut second, "about:history");
    sync_until([&mut first, &mut second], HISTORY, "page 1,page 2");
    let url = pages.url("/1.html");
    second.eval(&format!(
        "ladybird.sendMessage('removeHistoryEntry', {{ url: '{url}' }}); ''"
    ));
    sync_until([&mut first, &mut second], HISTORY, "page 2");

    // As the button of about:settings does.
    open(&mut second, "about:settings");
    second.eval(
        "ladybird.sendMessage('clearBrowsingData', { cachedFiles: false, history: true, downloadHistory: false, siteData: false }); ''",
    );
    open(&mut second, "about:history");
    sync_until([&mut first, &mut second], HISTORY, "");
}
