use serde_json::json;

use crate::support::{Browser, Pages};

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
