use serde_json::{Value, json};

use crate::support::{Browser, Pages, extension_directory};

/// A quiet tone of six seconds, made in the page, with the metadata of a media session. Ladybird shows only media that
/// plays sound and lasts five seconds or more. The button starts it, as a user does.
const SONG: &str = r#"<!doctype html><title>song</title>
<button id=play style="width: 200px; height: 60px">Play</button>
<audio id=audio loop></audio>
<script>
const samples = 48000;
const wav = new DataView(new ArrayBuffer(44 + samples));
const text = (offset, string) => [...string].forEach((c, i) => wav.setUint8(offset + i, c.charCodeAt(0)));
text(0, 'RIFF'); wav.setUint32(4, 36 + samples, true); text(8, 'WAVEfmt ');
wav.setUint32(16, 16, true); wav.setUint16(20, 1, true); wav.setUint16(22, 1, true);
wav.setUint32(24, 8000, true); wav.setUint32(28, 8000, true); wav.setUint16(32, 1, true); wav.setUint16(34, 8, true);
text(36, 'data'); wav.setUint32(40, samples, true);
for (let i = 0; i < samples; i++) wav.setUint8(44 + i, i % 2 ? 129 : 127);
const audio = document.getElementById('audio');
audio.volume = 0.05;
audio.src = URL.createObjectURL(new Blob([wav], { type: 'audio/wav' }));
navigator.mediaSession.metadata = new MediaMetadata({ title: 'Lazybird Song', artist: 'Lazybird' });
document.getElementById('play').onclick = () => audio.play().then(() => document.title = 'playing');
</script>"#;

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn playing_media_shows_in_the_systems_media_controls() {
    let pages = Pages::serve(&[("/song.html", SONG)]);
    let mut browser = Browser::start(&[pages.url("/song.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "song");
    browser.click_page("#play");
    browser.wait_for("the song in Now Playing", |state| {
        state["now_playing"]["title"] == "Lazybird Song" && state["now_playing"]["playing"] == true
    });

    browser.eval("document.getElementById('audio').pause()");
    browser.wait_for("Now Playing to show the pause", |state| {
        state["now_playing"]["playing"] == false
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_systems_media_controls_command_the_page() {
    let pages = Pages::serve(&[("/song.html", SONG)]);
    let mut browser = Browser::start(&[pages.url("/song.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "song");
    browser.eval(
        "for (const action of ['nexttrack', 'previoustrack'])
            navigator.mediaSession.setActionHandler(action, () => document.title = action);",
    );
    browser.click_page("#play");
    browser.wait_for("the song in Now Playing", |state| {
        state["now_playing"]["title"] == "Lazybird Song" && state["now_playing"]["playing"] == true
    });

    let paused = "JSON.stringify(document.getElementById('audio').paused)";
    for (command, is_paused) in [("pause", true), ("play", false), ("toggle", true)] {
        browser.request(json!({ "op": "media_command", "command": command }));
        browser.wait_for_eval(paused, json!(is_paused));
        // What a toggle does depends on the state that the controls show.
        browser.wait_for("Now Playing to follow the page", |state| {
            state["now_playing"]["playing"] == !is_paused
        });
    }
    for (command, action) in [("next", "nexttrack"), ("previous", "previoustrack")] {
        browser.request(json!({ "op": "media_command", "command": command }));
        browser.wait_for("the page's handler", |state| {
            state["tabs"][0]["title"] == action
        });
    }
}

/// The badge counts the commands that the extension got, and has the first letter of the last one.
const MEDIA_KEYS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Media Keys Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "media-keys-test@lazybird.org" } },
  "browser_action": { "default_title": "Media Keys Test" },
  "commands": {
    "play": { "suggested_key": { "default": "MediaPlayPause" }, "description": "Play" },
    "next": { "suggested_key": { "default": "MediaNextTrack" }, "description": "Next" },
    "back": { "suggested_key": { "default": "MediaPrevTrack" }, "description": "Back" }
  },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"let count = 0;
browser.commands.onCommand.addListener(name => browser.browserAction.setBadgeText({ text: `${++count}${name[0]}` }));
browser.browserAction.setBadgeText({ text: "ready" });"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_gets_the_media_keys_that_no_page_has() {
    let extension = extension_directory(MEDIA_KEYS_EXTENSION);
    let pages = Pages::serve(&[
        ("/song.html", SONG),
        ("/quiet.html", "<!doctype html><title>quiet</title>"),
    ]);
    let mut browser = Browser::start_with_extension(&[pages.url("/song.html")], extension.path());
    let badge = |state: &Value| state["extensions"][0]["badge"].clone();
    browser.wait_for("the extension and the page", |state| {
        badge(state) == "ready" && state["tabs"][0]["title"] == "song"
    });
    for (key, expected) in [("play", "1p"), ("next", "2n"), ("previous", "3b")] {
        browser.request(json!({ "op": "media_key", "key": key }));
        browser.wait_for(expected, |state| badge(state) == expected);
    }

    browser.click_page("#play");
    browser.wait_for("the song in Now Playing", |state| {
        state["now_playing"]["playing"] == true
    });
    browser.request(json!({ "op": "media_key", "key": "play" }));

    browser.eval(&format!("location.href = {:?}", pages.url("/quiet.html")));
    browser.wait_for("the song to leave Now Playing", |state| {
        state["tabs"][0]["title"] == "quiet" && state["now_playing"].is_null()
    });
    browser.request(json!({ "op": "media_key", "key": "next" }));
    let state = browser.wait_for("the next command", |state| badge(state) != "3b");
    assert_eq!(badge(&state), "4n", "the key was the song's meanwhile");
}

const VIDEO: &str = r#"<!doctype html><title>video</title>
<video id=video src="/video-with-sound.webm" loop muted></video>
<button id=float>Float</button>
<script>
    const video = document.getElementById('video');
    document.getElementById('float').onclick = () => video.requestPictureInPicture();
    video.onloadeddata = () => document.title = 'loaded';
    video.onenterpictureinpicture = () => document.title = 'floating';
    video.onleavepictureinpicture = () => document.title = 'back';
</script>"#;

/// AppKit frees the window only after it closed, so a crash there comes after the page heard that the window closed.
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_browser_outlives_its_picture_in_picture_windows() {
    let pages = Pages::serve_with_files(
        &[("/video.html", VIDEO)],
        &[(
            "/video-with-sound.webm",
            include_bytes!("fixtures/video-with-sound.webm"),
        )],
    );
    let mut browser = Browser::start(&[pages.url("/video.html")]);
    let title_is = |title: &'static str| move |state: &Value| state["tabs"][0]["title"] == title;
    browser.wait_for("the video", title_is("loaded"));
    // The second window opens after the first one is freed.
    for _ in 0..2 {
        browser.click_page("#float");
        browser.wait_for("the window to open", title_is("floating"));
        browser.eval("document.exitPictureInPicture().then(() => 'closed')");
        browser.wait_for("the window to close", title_is("back"));
        for width in [900, 1000] {
            browser.request(json!({ "op": "resize", "width": width, "height": 700, "steps": 10 }));
        }
    }
}
