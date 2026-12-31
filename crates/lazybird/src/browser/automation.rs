//! The channel is off unless `LAZYBIRD_AUTOMATION_SOCKET` names a Unix socket. The browser then listens on that socket.
//! Release builds have no channel: with it, any program that starts the browser could use the sites that the user is
//! signed in to.
//!
//! Each request is a JSON object on its own line, with an `id`. The reply is on its own line and has the same `id`. A
//! reply has `ok` and the result of the request, or `error`. Requests go to the window that the user works in, or to
//! the window whose ID is in `window`.
//!
//! - `{"op": "state"}` returns the state of the window: the tabs with what the engine told about each URL under
//!   `address`, the cursor each page asked for and the `crash` of a page that crashed, `Crashed` or `OutOfMemory`,
//!   what shows over the page, the position of the page in the window, the refresh rate of the window's display, and
//!   the IDs of every window in `windows`.
//! - `{"op": "events"}` returns the names of the engine's events since the last `events` request. Use it to wait for
//!   an event.
//! - `{"op": "action", "name": "lazybird::ViewSource"}` dispatches an action, as its key binding does.
//! - `{"op": "click_notification", "title": "..."}` clicks the notification with the title, as the user does.
//! - `{"op": "eval", "script": "document.title"}` runs a script in the page of the active tab and returns the result.
//!   With `"tab": 7`, it runs the script in the page of that tab, which can be an extension's sidebar.
//! - `{"op": "click_page", "selector": "#go"}` clicks the middle of the element in the page of the active tab. It
//!   sends the engine the same mouse events as a click on the page.
//! - `{"op": "look_up", "selector": "#word"}` looks up the word in the middle of the element in the page of the active
//!   tab, as a force click does. `state` shows the definition that the window showed last under `definition`: the
//!   `tab`, the `text`, the start of its baseline as the engine gave it in device pixels of the page (`position`) and in
//!   the window (`window_position`), and the `font` family. The engine answers on macOS only.
//! - `{"op": "locked_move", "dx": 10, "dy": -5}` moves the pointer that the page of the active tab locked, by `dx` and
//!   `dy` in device pixels. It sends the engine the same mouse event as a move of the mouse while the pointer is locked.
//!   `state` shows the lock under `pointer_lock`: the `tab`, and the `notice` while it shows.
//! - `{"op": "menu", "item": "Mute Tab"}` picks the item of the open menu. `{"op": "tab_menu"}` opens the menu of the
//!   active tab. `{"op": "history_menu", "back": true}` opens the menu of the pages that the active tab can go back
//!   to, or forward to when `back` is false, as a right click on the back or forward button does.
//! - `{"op": "find_option", "option": "regex"}` presses a button of the open find bar: `case`, `word` or `regex`.
//!   `state` shows the bar under `find`: its `text`, its `result` as the bar says it, such as "2 of 5", and the number
//!   of `markers` beside the scrollbar.
//! - `{"op": "extensions_panel"}` opens the panel of the extensions button, or closes it.
//! - `{"op": "extension_button", "extension": "addon@example.org"}` clicks the toolbar button of the extension.
//!   With `"menu": true`, it opens the menu of the button, or of the row of an extension that has no button.
//!   With `"page_action": true`, it is the button of the extension's page action.
//!   With `"menu": true`, it opens the menu of the button, as a right click does. With `"middle": true`, it is a
//!   middle click. `modifiers` lists the keys held, as for `mouse`.
//!   `state` shows a dialog of its popup under `popup_dialog`, and the color of its page under `popup_background`.
//! - `{"op": "answer", "prompt": "external_url", "accept": false}` answers a prompt of the page, as its buttons do.
//!   `{"op": "answer", "prompt": "authentication", "accept": true, "username": "...", "password": "..."}` types the
//!   user name and password into the sign-in dialog first. The other prompts are `dialog`, which also answers with
//!   `accept`; `paste`, whose button can be pressed only a moment after it shows; `permission`, which allows once or
//!   blocks; and `passkey`, which takes the index of a `choice` or a `pin` instead of `accept`, and closes the step
//!   without an answer when it gets neither.
//! - `{"op": "site_settings"}` opens the site settings panel of the active tab, as its button does. With
//!   `"menu": "autoplay"`, it also opens the autoplay menu of the panel, as the button of the panel does.
//! - `{"op": "media_command", "command": "pause"}` gives the browser a command of the system's media controls, as their
//!   buttons and the media keys do, on macOS only. The other commands are `play`, `toggle`, `next` and `previous`.
//! - `{"op": "media_key", "key": "play"}` presses a media key of the keyboard, as it comes to the active app, on macOS
//!   only. The other keys are `next` and `previous`. Elsewhere, `key` presses `xf86audioplay`.
//! - `{"op": "edit_top_site", "index": 0}` opens the fields of the site on the new tab page, as its pencil does. `state`
//!   lists the sites that the page has under `top_sites`, each with its `title`, its `url` and whether it `has_favicon`.
//! - `{"op": "page_screenshot", "action": "start"}` starts a screenshot of the page, as the toolbar button does.
//!   `"visible"` saves the visible part of the page, and `"full_page"` saves the whole page. `"copy"`, `"download"` and
//!   `"cancel"` do what the buttons of the selection or the picture do. `state` shows the screenshot under
//!   `screenshot`: its `stage`, the `size` of its picture in device pixels, and the `selection` and the highlighted
//!   `element` in page points.
//! - `{"op": "accessibility"}` asks for the active tab's accessibility tree, as an assistive technology does, and
//!   returns the tree that the window holds: the `nodes`, the root first and each before its children, with their `id`,
//!   `role`, `name`, `value` and `children`, and the `focus`, `null` while the root has it. The first request returns no
//!   nodes: repeat it until the engine sent the tree. From then on, the window keeps the trees of the tabs it shows.
//! - `{"op": "accessibility_action", "node": 4, "action": "click"}` does to the node what an assistive technology
//!   does: `click`, `focus`, `scroll_into_view`, or `set_value` with a `value`.
//!
//! `state` shows the location bar under `location_bar`: its `text`, its `selected_text`, the `suggestions` it
//! shows, each with its `kind`, such as `Url` or `Search`, its `text` and its `title`, and the index of the highlighted one as `selected_suggestion`.
//! It lists the items of the open menu under `menu`, and those of them that have an image under `menu_images`.
//! It shows the extensions' toolbar buttons under `extensions`, each with its `id`, `badge` and `title`. It shows
//! whether the active tab's page has an article under `reader_view`: `Unavailable`, `Available`, `Opening` or `Open`.
//! It shows the extension sidebar that the window shows under `extension_sidebar`: its `tab`, `extension`, `name` and
//! `size`, and lists the extensions whose sidebar the user can show under `extension_sidebars`.
//! It lists the downloads that the engine reported under `downloads`, newest first, each with its `id`, `path`,
//! `status`, `status_text` and `bytes_per_second`. It shows what the system's media controls show under `now_playing`, on macOS only: the
//! `title`, and whether it is `playing`. `welcome` is true while the window shows the welcome screen, and
//! `bookmark_editor` while it shows the fields of a bookmark, a folder or a site of the new tab page. `sync` has the `state` of Lazybird Sync, such
//! as `Idle` or `Busy`, the sync `code` of a connected browser, and whether it `has_synced`.
//!
//! These requests give the window input as a user does. Positions are in points, from the top left of the window's
//! content.
//!
//! - `{"op": "mouse", "action": "click", "x": 10, "y": 20}` gives the window mouse button events. On macOS, AppKit
//!   delivers them as it delivers events from the user. Elsewhere, they go to the GPUI window, as events from the
//!   display server do. `action` is `click`, `down`, `up`, `drag` or `move`. `button` is `left` or `right`. `count`
//!   makes a click a double click. `modifiers` lists the keys held: `shift`, `control`, `alt` and `command`. AppKit
//!   sends a view only the moves that its tracking areas see the real pointer make. So a `move` goes to the GPUI
//!   window, as a move from AppKit does.
//!
//! AppKit cannot take the next requests as posted events. So they go to the GPUI window, as events from AppKit do. A
//! touchpad gesture happens where the pointer is. So each of these requests first moves the pointer to its position.
//!
//! - `{"op": "scroll", "x": 10, "y": 20, "dy": -100, "steps": 1}` scrolls in pixels, as a touchpad does. Each step
//!   scrolls by `dx` and `dy`. A negative delta moves the content up or left, as fingers that move that way do.
//! - `{"op": "pinch", "x": 10, "y": 20, "steps": 5, "delta": 0.1}` pinches by `delta` at each step. A positive `delta`
//!   makes the content larger.
//! - `{"op": "drop_files", "x": 10, "y": 20, "paths": ["/tmp/a.txt"]}` drags the files from another application to the
//!   position and drops them there, as the system's drag and drop does.
//! - `{"op": "key", "keys": "secondary-l"}` presses the keystrokes. Spaces separate the keystrokes. `secondary` is
//!   Command on macOS and Control elsewhere.
//!   `{"op": "type", "text": "hello"}` types the text.
//!
//! An input request answers after the window draws the change. If the window does not draw, the request answers after
//! one second.
//!
//! - `{"op": "resize", "width": 900, "height": 600, "steps": 10}` resizes the window in steps, one frame apart, as a
//!   drag of its corner does. The top left of the window stays where it is.
//! - `{"op": "activate"}` brings the window to the front.
//! - `{"op": "screenshot", "path": "/tmp/a.png"}` writes a PNG of the window as the screen shows it, on macOS only.
//!   The remote layers that show the pages are blank in the PNG. So run the browser with `LAZYBIRD_COPY_FRAMES=1` to
//!   see the page in it. A window that is not on the screen can show a frame from before it went off the screen.

use std::{
    io::{self, BufRead as _, BufReader, Write as _},
    path::Path,
    sync::Arc,
    time::Duration,
};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    App, AppContext as _, AsyncApp, Context, ExternalPaths, FileDropEvent, Focusable as _,
    Keystroke, PinchEvent, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, ScrollSource,
    TouchPhase, Window, WindowHandle, point, px,
};
use parking_lot::Mutex;
use serde_json::{Value, json};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

use super::{Browser, page_popups::Entry, prompts::dialogs::PageDialog};
use crate::{
    engine::{
        EngineEvent, ExtensionButton, ExtensionClick, PageCursor, PasskeyAnswer, PermissionOutcome,
    },
    hub::Hub,
    page::modifier_bits,
    sync::SyncClient,
};

std::cfg_select! {
    target_os = "macos" => {
        mod appkit;
        use self::appkit as platform;
    }
    _ => {
        mod synthetic;
        use self::synthetic as platform;
    }
}

/// There is no move kind. AppKit sends a view only the moves that its tracking areas see the real pointer make. A
/// posted event is not such a move.
#[derive(Clone, Copy, Debug, PartialEq)]
enum MouseEventKind {
    LeftDown,
    LeftUp,
    RightDown,
    RightUp,
    LeftDragged,
}

#[derive(Default)]
pub struct EventLog(Mutex<Vec<String>>);

impl EventLog {
    fn record(&self, event: &EngineEvent) {
        // Frames come too often to keep. A test checks nothing in them.
        if matches!(event, EngineEvent::FrameReady(_)) {
            return;
        }
        self.0.lock().push(event.name());
    }
}

/// This global exists only while the channel runs.
pub struct Automation {
    events: Arc<EventLog>,
    /// The engine sends the result of a script with the request number of the script.
    scripts: Mutex<Vec<(u64, futures::channel::oneshot::Sender<Option<String>>)>>,
}

impl gpui::Global for Automation {}

struct Request {
    line: String,
    reply: std::sync::mpsc::Sender<String>,
}

impl Automation {
    pub fn start(cx: &mut App) {
        if !cfg!(debug_assertions) {
            return;
        }
        let Some(path) = std::env::var_os("LAZYBIRD_AUTOMATION_SOCKET") else {
            return;
        };
        let listener = match listen(Path::new(&path)) {
            Ok(listener) => listener,
            Err(error) => {
                log::error!("Unable to listen for automation: {error}");
                return;
            }
        };
        log::info!("Listening for automation on {}", path.to_string_lossy());
        cx.set_global(Self {
            events: Arc::default(),
            scripts: Mutex::default(),
        });

        // The socket blocks. So a dedicated thread reads it and sends each request to the foreground.
        let (sender, mut requests) = mpsc::unbounded::<Request>();
        cx.background_executor()
            .dedicated()
            .name("automation")
            .spawn(move |_| async move {
                for stream in listener.incoming().flatten() {
                    let sender = sender.clone();
                    std::thread::spawn(move || serve(stream, sender));
                }
            })
            .detach();
        cx.spawn(async move |cx| {
            while let Some(request) = requests.next().await {
                let reply = handle(&request.line, cx).await;
                request.reply.send(reply).ok();
            }
        })
        .detach();
    }

    pub fn record(event: &EngineEvent, cx: &App) {
        let Some(automation) = cx.try_global::<Self>() else {
            return;
        };
        automation.events.record(event);
        // A test clicks the notifications that pages show. They stay off the desktop, unless the test is of the system's.
        if std::env::var_os("LAZYBIRD_SYSTEM_NOTIFICATIONS").is_none()
            && let (EngineEvent::Ready(Ok(())), Some(engine)) = (event, Hub::global(cx).engine())
        {
            engine.record_notifications();
        }
    }

    /// Returns `true` when a request of the channel waits for this result. Then the browser must not handle the result.
    pub fn take_script_result(request: u64, text: &Option<String>, cx: &App) -> bool {
        let Some(automation) = cx.try_global::<Self>() else {
            return false;
        };
        let mut scripts = automation.scripts.lock();
        let Some(index) = scripts.iter().position(|(id, _)| *id == request) else {
            return false;
        };
        let (_, sender) = scripts.remove(index);
        sender.send(text.clone()).ok();
        true
    }
}

/// Listens at the path, which only the user can connect to. A socket that an earlier browser left there goes, but any
/// other file stays, and listening fails.
fn listen(path: &Path) -> io::Result<UnixListener> {
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| is_socket(&metadata)) {
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    // On Windows, the socket has the permissions of its directory.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(listener)
}

#[cfg(unix)]
fn is_socket(metadata: &std::fs::Metadata) -> bool {
    std::os::unix::fs::FileTypeExt::is_socket(&metadata.file_type())
}

/// Windows keeps a socket as an empty file with a reparse point.
#[cfg(windows)]
fn is_socket(metadata: &std::fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    let attributes = std::os::windows::fs::MetadataExt::file_attributes(metadata);
    attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && !metadata.is_dir()
        && !metadata.is_symlink()
        && metadata.len() == 0
}

fn serve(stream: UnixStream, requests: mpsc::UnboundedSender<Request>) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else {
            return;
        };
        let (reply, answer) = std::sync::mpsc::channel();
        if requests.unbounded_send(Request { line, reply }).is_err() {
            return;
        }
        let Ok(answer) = answer.recv() else {
            return;
        };
        if writeln!(writer, "{answer}").is_err() {
            return;
        }
    }
}

async fn handle(line: &str, cx: &mut AsyncApp) -> String {
    let request: Value = serde_json::from_str(line).unwrap_or(Value::Null);
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let result = match request.get("op").and_then(Value::as_str) {
        Some("eval") => eval(&request, cx).await,
        Some("resize") => resize(&request, cx).await,
        Some("mouse" | "scroll" | "pinch" | "drop_files" | "key" | "type" | "activate") => {
            let result = cx.update(|cx| on_browser(&request, cx));
            // The change from an input shows only after the window draws it. The window takes the next input correctly
            // only after that. For example, a field that gets the keyboard focus takes typing only after it paints.
            if result.is_ok() {
                next_frame(&request, cx).await;
            }
            result
        }
        Some(_) => cx.update(|cx| on_browser(&request, cx)),
        None => Err("the request has no op".into()),
    };
    let mut reply = match result {
        Ok(Value::Object(object)) => Value::Object(object),
        Ok(value) => json!({ "value": value }),
        Err(error) => json!({ "error": error }),
    };
    reply["id"] = id;
    reply["ok"] = Value::Bool(reply.get("error").is_none());
    reply.to_string()
}

/// The window that the request names, or else the one that the user works in.
fn window_of(request: &Value, cx: &App) -> Result<WindowHandle<Browser>, String> {
    let hub = Hub::global(cx);
    match request["window"].as_u64() {
        Some(id) => hub
            .window(id)
            .ok_or_else(|| format!("no window has the ID {id}")),
        None => hub
            .focused_window()
            .ok_or_else(|| "no browser window is open".into()),
    }
}

fn on_browser(request: &Value, cx: &mut App) -> Result<Value, String> {
    let op = request["op"].as_str().unwrap_or_default();
    if op == "events" {
        let events = cx
            .try_global::<Automation>()
            .map(|automation| std::mem::take(&mut *automation.events.0.lock()))
            .unwrap_or_default();
        return Ok(json!({ "events": events }));
    }
    if op == "click_notification" {
        let title = request["title"].as_str().ok_or("the title is missing")?;
        let engine = Hub::global(cx)
            .engine()
            .ok_or("the engine is not running")?;
        engine.click_notification(title);
        return Ok(Value::Null);
    }
    let handle = window_of(request, cx)?;
    // The window updates the browser when it dispatches input. So dispatch input from `update_window`, not from an
    // update of the browser.
    if let Some(result) = cx
        .update_window(handle.into(), |_, window, cx| {
            on_window(op, request, window, cx)
        })
        .map_err(|error| format!("{error:#}"))?
    {
        return result;
    }
    handle
        .update(cx, |browser, window, cx| match op {
            "state" => Ok(browser.automation_state(window, cx)),
            "action" => {
                let name = request["name"].as_str().ok_or("the action has no name")?;
                let action = cx
                    .build_action(name, None)
                    .map_err(|error| format!("{error:#}"))?;
                window.dispatch_action(action, cx);
                Ok(Value::Null)
            }
            "click_page" => browser.automation_click_page(request, window, cx),
            "look_up" => browser.automation_look_up(request, window, cx),
            "locked_move" => browser.automation_locked_move(request),
            "accessibility" => {
                browser.automation_reads_accessibility = true;
                browser.request_accessibility_tree(window);
                Ok(browser.automation_accessibility())
            }
            "accessibility_action" => browser.automation_accessibility_action(request),
            "tab_menu" => {
                let tab = browser.active_tab.ok_or("no tab is active")?;
                browser.show_tab_menu(tab, window, cx);
                Ok(Value::Null)
            }
            "history_menu" => {
                let back = request["back"].as_bool().ok_or("`back` is missing")?;
                browser.request_history_menu(back, window.mouse_position());
                Ok(Value::Null)
            }
            "site_settings" => {
                if browser.site_settings.is_none() {
                    browser.toggle_site_settings(window, cx);
                }
                if request["menu"].as_str() == Some("autoplay") {
                    browser.show_autoplay_menu(window, cx);
                }
                Ok(Value::Null)
            }
            "media_command" => request["command"]
                .as_str()
                .ok_or_else(|| "the command is missing".to_owned())
                .and_then(send_media_command)
                .map(|()| Value::Null),
            "media_key" => request["key"]
                .as_str()
                .ok_or_else(|| "the key is missing".to_owned())
                .and_then(post_media_key)
                .map(|()| Value::Null),
            "edit_top_site" => {
                let index = request["index"].as_u64().ok_or("the index is missing")?;
                browser.edit_top_site(index as usize, window, cx);
                Ok(Value::Null)
            }
            "page_screenshot" => request["action"]
                .as_str()
                .ok_or_else(|| "the action is missing".to_owned())
                .and_then(|action| browser.automation_screenshot_action(action, window, cx))
                .map(|()| Value::Null),
            "find_option" => {
                let option = request["option"].as_str().ok_or("the option is missing")?;
                browser.automation_toggle_find_option(option, cx)?;
                Ok(Value::Null)
            }
            "menu" => browser.automation_choose_menu_item(request, window, cx),
            "extensions_panel" => {
                browser.toggle_extensions_panel(window, cx);
                Ok(Value::Null)
            }
            "extension_button" => {
                let id = request["extension"]
                    .as_str()
                    .ok_or("the extension is missing")?;
                let button = if request["page_action"].as_bool() == Some(true) {
                    ExtensionButton::PageAction
                } else {
                    ExtensionButton::Action
                };
                if request["menu"].as_bool() == Some(true) {
                    let index = browser
                        .extension_button_index(id, Some(button))
                        .or_else(|| browser.extension_button_index(id, None))
                        .ok_or_else(|| format!("the extension {id:?} has no button"))?;
                    browser.show_extension_menu(index, window, cx);
                } else {
                    let click = ExtensionClick {
                        button,
                        is_middle_click: request["middle"].as_bool() == Some(true),
                        modifiers: modifier_bits(&held_modifiers(request)?),
                    };
                    browser.click_extension(id, click, window, cx);
                }
                Ok(Value::Null)
            }
            "answer" => browser.automation_answer(request, window, cx),
            _ => Err(format!("no op {op:?}")),
        })
        .map_err(|error| format!("{error:#}"))?
}

/// Returns `None` for a request that does not give the window input.
fn on_window(
    op: &str,
    request: &Value,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Value, String>> {
    let result = match op {
        "mouse" => post_mouse(request, window, cx),
        "scroll" => position(request).map(|position| {
            move_pointer(position, Default::default(), window, cx);
            let steps = request["steps"].as_u64().unwrap_or(1).max(1);
            let delta = |key| px(request[key].as_f64().unwrap_or_default() as f32);
            for _ in 0..steps {
                window.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(delta("dx"), delta("dy"))),
                        modifiers: Default::default(),
                        touch_phase: TouchPhase::Moved,
                        source: ScrollSource::Pointer,
                    }),
                    cx,
                );
            }
            Value::Null
        }),
        "pinch" => position(request).map(|position| {
            move_pointer(position, Default::default(), window, cx);
            let steps = request["steps"].as_u64().unwrap_or(1).max(1);
            let delta = request["delta"].as_f64().unwrap_or_default() as f32;
            let pinch = |phase, delta| {
                PlatformInput::Pinch(PinchEvent {
                    position,
                    delta,
                    modifiers: Default::default(),
                    phase,
                })
            };
            window.dispatch_event(pinch(TouchPhase::Started, 0.), cx);
            for _ in 0..steps {
                window.dispatch_event(pinch(TouchPhase::Moved, delta), cx);
            }
            window.dispatch_event(pinch(TouchPhase::Ended, 0.), cx);
            Value::Null
        }),
        "drop_files" => position(request).and_then(|position| {
            let paths = request["paths"]
                .as_array()
                .ok_or("the paths are missing")?
                .iter()
                .map(|path| path.as_str().map(std::path::PathBuf::from))
                .collect::<Option<_>>()
                .ok_or("a path isn't a string")?;
            for event in [
                FileDropEvent::Entered {
                    position,
                    paths: ExternalPaths(paths),
                },
                FileDropEvent::Pending { position },
                FileDropEvent::Submit { position },
                FileDropEvent::Exited,
            ] {
                window.dispatch_event(PlatformInput::FileDrop(event), cx);
            }
            Ok(Value::Null)
        }),
        "key" => (|| {
            let keys = request["keys"].as_str().ok_or("the keys are missing")?;
            let keystrokes = keys
                .split_whitespace()
                .map(|key| {
                    Keystroke::parse_with_os(key, cx.platform_info().os)
                        .map_err(|error| format!("{key:?} isn't a keystroke: {error:?}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            for keystroke in keystrokes {
                window.dispatch_keystroke(keystroke, cx);
            }
            Ok(Value::Null)
        })(),
        "type" => request["text"]
            .as_str()
            .ok_or_else(|| "the text is missing".to_owned())
            .map(|text| {
                for character in text.chars() {
                    let key = match character {
                        ' ' => "space".to_owned(),
                        character => character.to_lowercase().collect(),
                    };
                    let keystroke = Keystroke {
                        modifiers: Default::default(),
                        key,
                        key_char: Some(character.to_string()),
                    };
                    window.dispatch_keystroke(keystroke, cx);
                }
                Value::Null
            }),
        "activate" => {
            cx.activate(true);
            window.activate_window();
            Ok(Value::Null)
        }
        "screenshot" => (|| {
            let path = request["path"].as_str().ok_or("the path is missing")?;
            let (width, height) = platform::capture(window, path)?;
            Ok(json!({ "width": width, "height": height }))
        })(),
        _ => return None,
    };
    Some(result)
}

/// A scroll or a pinch of a touchpad happens where the pointer is. So move the pointer there before the gesture.
fn move_pointer(
    position: Point<Pixels>,
    modifiers: gpui::Modifiers,
    window: &mut Window,
    cx: &mut App,
) {
    window.dispatch_event(
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }),
        cx,
    );
}

/// In points, from the top left of the window's content.
fn position(request: &Value) -> Result<Point<Pixels>, String> {
    match (request["x"].as_f64(), request["y"].as_f64()) {
        (Some(x), Some(y)) => Ok(point(px(x as f32), px(y as f32))),
        _ => Err("the position is missing".into()),
    }
}

fn held_modifiers(request: &Value) -> Result<gpui::Modifiers, String> {
    let mut modifiers = gpui::Modifiers::default();
    for name in request["modifiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        match name {
            "shift" => modifiers.shift = true,
            "control" => modifiers.control = true,
            "alt" => modifiers.alt = true,
            "command" => modifiers.platform = true,
            other => return Err(format!("no modifier {other:?}")),
        }
    }
    Ok(modifiers)
}

fn post_mouse(request: &Value, window: &mut Window, cx: &mut App) -> Result<Value, String> {
    let position = position(request)?;
    let modifiers = held_modifiers(request)?;
    let action = request["action"].as_str().unwrap_or("click");
    if action == "move" {
        // AppKit sends a view only the moves that its tracking areas see the real pointer make. So send a move to the
        // GPUI window, as a move from AppKit does.
        move_pointer(position, modifiers, window, cx);
        return Ok(Value::Null);
    }
    let right = match request["button"].as_str().unwrap_or("left") {
        "left" => false,
        "right" => true,
        other => return Err(format!("no button {other:?}")),
    };
    let (down, up) = if right {
        (MouseEventKind::RightDown, MouseEventKind::RightUp)
    } else {
        (MouseEventKind::LeftDown, MouseEventKind::LeftUp)
    };
    let events: Vec<(MouseEventKind, usize)> = match action {
        "click" => {
            let count = request["count"].as_u64().unwrap_or(1).max(1) as usize;
            (1..=count)
                .flat_map(|count| [(down, count), (up, count)])
                .collect()
        }
        "down" => vec![(down, 1)],
        "up" => vec![(up, 1)],

        "drag" => vec![(MouseEventKind::LeftDragged, 1)],
        other => return Err(format!("no mouse action {other:?}")),
    };
    for (kind, count) in events {
        platform::post_mouse(window, cx, kind, position, count, modifiers)?;
    }
    Ok(Value::Null)
}

/// A window that is hidden does not draw. So this waits for one second at most.
async fn next_frame(request: &Value, cx: &mut AsyncApp) {
    let (sender, receiver) = futures::channel::oneshot::channel();
    let scheduled = cx.update(|cx| {
        let handle = window_of(request, cx).ok()?;
        cx.update_window(handle.into(), |_, window, _| {
            window.on_next_frame(|_, _| {
                sender.send(()).ok();
            });
            window.refresh();
        })
        .ok()
    });
    if scheduled.is_none() {
        return;
    }
    let timeout = cx.background_executor().timer(Duration::from_secs(1));
    futures::future::select(receiver, std::pin::pin!(timeout)).await;
}

async fn resize(request: &Value, cx: &mut AsyncApp) -> Result<Value, String> {
    let (Some(width), Some(height)) = (request["width"].as_f64(), request["height"].as_f64())
    else {
        return Err("the size is missing".into());
    };
    let steps = request["steps"].as_u64().unwrap_or(1).max(1);
    platform::resize(width, height, steps, cx).await?;
    Ok(Value::Null)
}

async fn eval(request: &Value, cx: &mut AsyncApp) -> Result<Value, String> {
    let script = request["script"]
        .as_str()
        .ok_or("the script is missing")?
        .to_owned();
    let (sender, receiver) = futures::channel::oneshot::channel();
    cx.update(|cx| -> Result<(), String> {
        let handle = Hub::global(cx)
            .focused_window()
            .ok_or("no browser window is open")?;
        handle
            .update(cx, |browser, _, cx| {
                let tab = request["tab"].as_u64().or(browser.active_tab);
                let (Some(engine), Some(tab)) = (browser.engine.clone(), tab) else {
                    return Err("no tab is active".to_owned());
                };
                browser.next_script_request += 1;
                let id = browser.next_script_request;
                cx.global::<Automation>().scripts.lock().push((id, sender));
                engine.evaluate(tab, id, &script);
                Ok(())
            })
            .map_err(|error| format!("{error:#}"))?
    })?;
    let timeout = cx.background_executor().timer(Duration::from_secs(10));
    match futures::future::select(receiver, std::pin::pin!(timeout)).await {
        futures::future::Either::Left((Ok(text), _)) => Ok(json!({
            "value": text.as_deref().and_then(script_value),
        })),
        _ => Err("the script did not finish in time".into()),
    }
}

/// `"PointingHand"`, `"Hidden"`, or `{"width": 16, "height": 16, "hotspot": [3, 4]}` for an image.
fn automation_cursor(cursor: &PageCursor) -> Value {
    match cursor {
        PageCursor::Standard(style) => json!(format!("{style:?}")),
        PageCursor::Hidden => json!("Hidden"),
        PageCursor::Image(image) => json!({
            "width": image.width,
            "height": image.height,
            "hotspot": [image.hotspot_x, image.hotspot_y],
        }),
    }
}

impl Browser {
    fn automation_state(&self, window: &Window, cx: &mut Context<Self>) -> Value {
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|tab| {
                json!({
                    "id": tab.id,
                    "title": tab.title.as_ref(),
                    "url": tab.url.as_ref(),
                    "address": {
                        "address_text": tab.address.address_text,
                        "display_text": tab.address.display_text,
                        "host": tab.address.host,
                        "is_insecure": tab.address.is_insecure,
                    },
                    "loading": tab.is_loading,
                    "pinned": tab.pinned,
                    "muted": tab.muted,
                    "engine_muted": tab.engine_muted,
                    "playing_audio": tab.indicators.playing_audio,
                    "zoom": tab.zoom,
                    "unloaded": tab.unloaded,
                    "can_go_back": tab.can_go_back,
                    "cursor": automation_cursor(&tab.cursor),
                    "crash": tab.crash.map(|crash| format!("{crash:?}")),
                    "page_background": tab.page_background.map(hex_color),
                })
            })
            .collect();
        let tab = self.active_tab();
        let dialog = tab.and_then(|tab| {
            tab.dialog
                .as_ref()
                .map(|dialog| automation_dialog(dialog, &tab.address.host))
        });
        let popup_dialog = self.extension_buttons.popup_dialog.as_ref().map(|dialog| {
            automation_dialog(dialog, &self.extension_popup_name().unwrap_or_default())
        });
        let passkey = tab
            .and_then(|tab| tab.passkey.as_ref())
            .map(|state| format!("{:?}", state.prompt().step));
        let permission = tab
            .and_then(|tab| tab.permission_prompts.first())
            .map(|pending| format!("{:?}", pending.prompt().permission));
        let menu = self
            .page_popup
            .as_ref()
            .map(|popup| menu_labels(&popup.entries(), ""));
        let menu_images = self
            .page_popup
            .as_ref()
            .map(|popup| menu_labels_with_images(&popup.entries(), ""));
        let page = {
            let page_state = self.page_state.borrow();
            page_state
                .origin()
                .zip(page_state.last_size())
                .map(|(origin, (size, scale_factor))| {
                    json!({
                        "x": origin.x.as_f32(),
                        "y": origin.y.as_f32(),
                        "width": size.width as f32 / scale_factor,
                        "height": size.height as f32 / scale_factor,
                    })
                })
        };
        let mut state = json!({
            "window": self.window_id,
            "windows": Hub::global(cx).window_ids(),
            "private": self.privacy.is_private(),
            "active_tab": self.active_tab,
            "tabs": tabs,
            "dialog": dialog,
            "popup_dialog": popup_dialog,
            "popup_background": self.extension_buttons.popup_background.map(hex_color),
            "passkey": passkey,
            "permission": permission,
            "paste_prompt": self.paste_prompt.as_ref().map(|prompt| json!({ "enabled": prompt.enabled() })),
            "tooltip": self.tooltip.as_ref().and_then(|bubble| bubble.shown_text()),
            "validation_message": self.validation_message.as_ref().and_then(|bubble| bubble.shown_text()),
            "definition": self.shown_definition.as_ref().map(|shown| json!({
                "tab": shown.tab,
                "text": shown.lookup.text,
                "position": [shown.lookup.position.0, shown.lookup.position.1],
                "window_position": [shown.position.x.as_f32(), shown.position.y.as_f32()],
                "font": shown.lookup.font.as_ref().map(|font| font.family.clone()),
            })),
            "notice": self.notice_message(),
            "pointer_lock": self.pointer_lock.as_ref().map(|lock| json!({
                "tab": lock.tab(),
                "notice": lock.shows_notice().then(|| lock.notice_text()),
            })),
            "menu": menu,
            "devtools_port": Hub::global(cx).devtools_port(),
            "page": page,
            "bookmarks_bar": self.shows_bookmarks_bar(cx),
            "bookmark_editor": self.edits_bookmark(),
            "sync": {
                "state": format!("{:?}", SyncClient::state(cx)),
                "code": SyncClient::code(cx).map(ToString::to_string),
                "has_synced": SyncClient::time_since_sync(cx).is_some(),
            },
            "bar_colors": {
                "toolbar": hex_color(self.bars.toolbar.chrome),
                "tabs": hex_color(self.bars.tabs.sidebar),
            },
            "welcome": self.shows_welcome(),
            "reader_view": format!("{:?}", self.active_reader_view()),
            "location_bar": self.automation_location_bar(cx),
            "find": self.find_bar.as_ref().map(|bar| json!({
                "text": bar.text(cx).as_ref(),
                "result": bar.result_text(cx).as_ref(),
                "markers": bar.marker_count(),
            })),
            "top_sites": self.automation_top_sites(),
            "site_settings": self.automation_site_settings(),
            "screenshot": self.automation_screenshot(),
            "extensions": self.automation_extensions(),
            "extension_prompt": self.automation_extension_prompt(),
            "extension_sidebar": self.automation_extension_sidebar(),
            "extension_sidebars": self.extension_sidebars.choices.iter().map(|choice| choice.id.clone()).collect::<Vec<_>>(),
            "downloads": self.downloads.read(cx).items().iter().map(|item| json!({
                "id": item.id,
                "path": item.path,
                "status": format!("{:?}", item.status),
                "status_text": item.status_text,
                "bytes_per_second": item.bytes_per_second,
            })).collect::<Vec<_>>(),
            "scale_factor": window.scale_factor(),
            "refresh_rate": self.display().map(|display| display.refresh_rate),
            "size": [window.viewport_size().width.as_f32(), window.viewport_size().height.as_f32()],
            "now_playing": now_playing(),
        });
        // One more field in the macro goes over the compiler's recursion limit.
        state["menu_images"] = json!(menu_images);
        state
    }

    fn automation_location_bar(&self, cx: &App) -> Value {
        let location_bar = self.location_bar.read(cx);
        let suggestions: Vec<Value> = location_bar
            .suggestions()
            .iter()
            .map(|suggestion| {
                json!({
                    "kind": format!("{:?}", suggestion.kind),
                    "text": suggestion.text,
                    "title": suggestion.title,
                    "can_be_inline_completed": suggestion.can_be_inline_completed,
                })
            })
            .collect();
        json!({
            "text": location_bar.text(cx),
            "selected_text": location_bar.selected_text(cx),
            "suggestions": suggestions,
            "selected_suggestion": location_bar.selected_suggestion(),
        })
    }

    fn automation_site_settings(&self) -> Value {
        let Some(panel) = &self.site_settings else {
            return Value::Null;
        };
        match panel.settings() {
            None => json!({ "loading": true }),
            Some(None) => json!({ "has_site": false }),
            Some(Some(settings)) => json!({
                "has_site": true,
                "host": settings.host,
                "autoplay": settings.autoplay.label(),
                "force_dark": settings.force_dark,
                "content_blocking": settings.content_blocking,
                "can_toggle_content_blocking": settings.can_toggle_content_blocking,
                "blocked": settings.blocked_resources.len(),
                "can_reset": settings.can_reset,
            }),
        }
    }

    fn automation_click_page(
        &mut self,
        request: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let selector = request["selector"]
            .as_str()
            .ok_or("the selector is missing")?;
        let right = request["button"].as_str() == Some("right");
        let (Some(engine), Some(tab)) = (self.engine.clone(), self.active_tab) else {
            return Err("no tab is active".into());
        };
        self.automation_at_element(selector, tab, &engine, window, cx, move |engine, x, y| {
            let button = if right {
                ladybird_sys::LB_BUTTON_SECONDARY
            } else {
                ladybird_sys::LB_BUTTON_PRIMARY
            };
            for (kind, buttons) in [
                (ladybird_sys::LB_MOUSE_MOVE, 0),
                (ladybird_sys::LB_MOUSE_DOWN, button),
                (ladybird_sys::LB_MOUSE_UP, 0),
            ] {
                engine.mouse_event(
                    tab,
                    &ladybird_sys::LbMouseEvent {
                        r#type: kind,
                        x,
                        y,
                        button: if kind == ladybird_sys::LB_MOUSE_MOVE {
                            0
                        } else {
                            button
                        },
                        buttons,
                        click_count: 1,
                        ..Default::default()
                    },
                );
            }
        });
        Ok(Value::Null)
    }

    fn automation_accessibility(&self) -> Value {
        let Some(tree) = self.active_tab().and_then(|tab| tab.accessibility.as_ref()) else {
            return json!({ "nodes": [], "focus": null });
        };
        let tree = tree.borrow();
        let nodes: Vec<Value> = tree
            .nodes_in_tree_order()
            .into_iter()
            .map(|node| {
                json!({
                    "id": node.id,
                    "role": node.role,
                    "name": node.name,
                    "value": node.value,
                    "children": node.children,
                })
            })
            .collect();
        json!({ "nodes": nodes, "focus": tree.focus() })
    }

    fn automation_accessibility_action(&mut self, request: &Value) -> Result<Value, String> {
        use gpui::accesskit::{Action, ActionData};

        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab()) else {
            return Err("no tab is active".into());
        };
        let tree = tab
            .accessibility
            .as_ref()
            .ok_or("ask for the tree with `accessibility` first")?
            .borrow();
        let id = request["node"].as_i64().ok_or("`node` is missing")?;
        let node = tree.node(id).ok_or(format!("the tree has no node {id}"))?;
        let (action, data) = match request["action"].as_str() {
            Some("click") => (Action::Click, None),
            Some("focus") => (Action::Focus, None),
            Some("scroll_into_view") => (Action::ScrollIntoView, None),
            Some("set_value") => (
                Action::SetValue,
                Some(ActionData::Value(
                    request["value"].as_str().unwrap_or_default().into(),
                )),
            ),
            _ => return Err("`action` is not click, focus, scroll_into_view or set_value".into()),
        };
        if !crate::page_accessibility::supported_actions(node).contains(&action) {
            return Err(format!("node {id} has no {action:?} action"));
        }
        let command = crate::page_accessibility::engine_action(action, data.as_ref(), node)
            .ok_or("the engine has no such action")?;
        engine.accessibility_action(tab.id, id, command);
        Ok(Value::Null)
    }

    fn automation_locked_move(&mut self, request: &Value) -> Result<Value, String> {
        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) else {
            return Err("no tab is active".into());
        };
        engine.mouse_event(
            tab,
            &ladybird_sys::LbMouseEvent {
                r#type: ladybird_sys::LB_MOUSE_MOVE,
                has_locked_movement: true,
                locked_movement_x: request["dx"].as_f64().unwrap_or_default() as f32,
                locked_movement_y: request["dy"].as_f64().unwrap_or_default() as f32,
                ..Default::default()
            },
        );
        Ok(Value::Null)
    }

    fn automation_look_up(
        &mut self,
        request: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let selector = request["selector"]
            .as_str()
            .ok_or("the selector is missing")?;
        let (Some(engine), Some(tab)) = (self.engine.clone(), self.active_tab) else {
            return Err("no tab is active".into());
        };
        self.automation_at_element(selector, tab, &engine, window, cx, move |engine, x, y| {
            engine.look_up(tab, x as i32, y as i32);
        });
        Ok(Value::Null)
    }

    /// Scrolls the element into view and calls `action` with its middle, in device pixels of the page.
    fn automation_at_element(
        &mut self,
        selector: &str,
        tab: crate::engine::TabId,
        engine: &crate::engine::Engine,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&crate::engine::Engine, f32, f32) + 'static,
    ) {
        // The page gives the position of the element in CSS pixels of the viewport.
        let selector_json = serde_json::to_string(selector).unwrap_or_default();
        let script = format!(
            "(() => {{ const e = document.querySelector({selector_json}); if (!e) return null; e.scrollIntoView({{block: 'center'}}); const r = e.getBoundingClientRect(); return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2, devicePixelRatio]); }})()"
        );
        self.next_script_request += 1;
        let id = self.next_script_request;
        let (sender, receiver) = futures::channel::oneshot::channel();
        cx.global::<Automation>().scripts.lock().push((id, sender));
        engine.evaluate(tab, id, &script);
        let engine = engine.clone();
        cx.spawn_in(window, async move |_, _| {
            let Ok(Some(text)) = receiver.await else {
                return;
            };
            let Some(Ok([x, y, ratio])) =
                script_value(&text).map(serde_json::from_value::<[f32; 3]>)
            else {
                log::warn!("Automation: nothing in the page matches the selector: {text}");
                return;
            };
            action(&engine, x * ratio, y * ratio);
        })
        .detach();
    }

    fn automation_choose_menu_item(
        &mut self,
        request: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let path = request["item"].as_str().ok_or("the item is missing")?;
        let entries = self
            .page_popup
            .as_ref()
            .map(|popup| popup.entries())
            .ok_or("no menu is open")?;
        let Some(Entry::Item {
            enabled, on_click, ..
        }) = find_item(&entries, "", path)
        else {
            return Err(format!("the menu has no item {path:?}"));
        };
        if !enabled {
            return Err(format!("the menu item {path:?} can't be picked"));
        }
        // A menu that GPUI draws gives the focus back when the user picks an item.
        let menu_has_focus = self
            .open_page_popup_menu()
            .is_some_and(|menu| menu.focus_handle(cx).contains_focused(window, cx));
        self.close_page_popup(cx);
        if menu_has_focus {
            let focus = self
                .tab_view_focus(cx)
                .unwrap_or_else(|| self.page_focus.clone());
            window.focus(&focus, cx);
        }
        // The item updates the browser itself, as it does from the menu. So run it after this update ends.
        let handle = window.window_handle();
        cx.defer(move |cx| {
            handle.update(cx, |_, window, cx| on_click(window, cx)).ok();
        });
        Ok(Value::Null)
    }

    fn automation_answer(
        &mut self,
        request: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let tab = self.active_tab.ok_or("no tab is active")?;
        let accept = request["accept"].as_bool().unwrap_or(false);
        match request["prompt"].as_str().unwrap_or_default() {
            "dialog" | "external_url" => {
                if self.active_tab().is_none_or(|tab| tab.dialog.is_none()) {
                    return Err("no dialog shows".into());
                }
                self.close_page_dialog(tab, accept, window, cx);
            }
            "authentication" => {
                let Some(PageDialog::Authentication {
                    username, password, ..
                }) = self.active_tab().and_then(|tab| tab.dialog.as_ref())
                else {
                    return Err("no sign-in dialog shows".into());
                };
                for (input, field) in [
                    (username.clone(), "username"),
                    (password.clone(), "password"),
                ] {
                    let text = request[field].as_str().unwrap_or_default().to_owned();
                    input.update(cx, |input, cx| input.set_value(text, window, cx));
                }
                self.close_page_dialog(tab, accept, window, cx);
            }
            "paste" => {
                let prompt = self.paste_prompt.as_ref().ok_or("no Paste button shows")?;
                if accept && !prompt.enabled() {
                    return Err("the Paste button can't be pressed yet".into());
                }
                self.answer_paste_prompt(accept);
            }
            "passkey" => {
                let answer = match (request["choice"].as_u64(), request["pin"].as_str()) {
                    (Some(choice), _) => PasskeyAnswer::Choice(choice as u32),
                    (None, Some(pin)) => PasskeyAnswer::Pin(pin.to_owned()),
                    (None, None) => PasskeyAnswer::Nothing,
                };
                let request = self
                    .active_tab()
                    .and_then(|tab| tab.passkey.as_ref())
                    .map(|state| state.prompt().request)
                    .ok_or("no passkey step shows")?;
                self.answer_passkey_prompt(tab, request, answer, window, cx);
            }
            "permission" => {
                let outcome = if accept {
                    PermissionOutcome::AllowOnce
                } else {
                    PermissionOutcome::Block
                };
                self.answer_permission_prompt(tab, outcome, false, cx);
            }
            other => return Err(format!("no prompt {other:?}")),
        }
        cx.notify();
        Ok(Value::Null)
    }
}

fn hex_color(color: gpui::Hsla) -> String {
    let color = gpui::Rgba::from(color);
    let byte = |channel: f32| (channel * 255.).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

fn menu_labels(entries: &[Entry], prefix: &str) -> Vec<String> {
    let mut labels = Vec::new();
    for entry in entries {
        match entry {
            Entry::Item { label, .. } => labels.push(format!("{prefix}{label}")),
            Entry::Submenu { label, entries, .. } => {
                labels.extend(menu_labels(entries, &format!("{prefix}{label} > ")))
            }
            Entry::Label(_) | Entry::Custom(_) | Entry::Separator => {}
        }
    }
    labels
}

fn menu_labels_with_images(entries: &[Entry], prefix: &str) -> Vec<String> {
    let mut labels = Vec::new();
    for entry in entries {
        if let Entry::Item {
            label,
            image: Some(_),
            ..
        }
        | Entry::Submenu {
            label,
            image: Some(_),
            ..
        } = entry
        {
            labels.push(format!("{prefix}{label}"));
        }
        if let Entry::Submenu { label, entries, .. } = entry {
            labels.extend(menu_labels_with_images(
                entries,
                &format!("{prefix}{label} > "),
            ));
        }
    }
    labels
}

fn automation_dialog(dialog: &PageDialog, page_name: &str) -> Value {
    match dialog {
        PageDialog::Message {
            kind,
            speaker,
            message,
            ..
        } => json!({
            "kind": format!("{kind:?}"),
            "title": super::prompts::dialogs::message_title(*kind, speaker, page_name).as_ref(),
            "message": message.as_ref(),
        }),
        PageDialog::Date { input_type, .. } => {
            json!({ "kind": "Date", "type": input_type })
        }
        PageDialog::Color { .. } => json!({ "kind": "Color" }),
        PageDialog::ExternalUrl {
            url, application, ..
        } => json!({
            "kind": "ExternalUrl",
            "url": url.as_ref(),
            "application": application.as_ref().map(|name| name.as_ref()),
        }),
        PageDialog::Authentication {
            origin, message, ..
        } => json!({
            "kind": "Authentication",
            "origin": origin.as_ref(),
            "message": message.as_ref(),
        }),
    }
}

fn find_item(entries: &[Entry], prefix: &str, path: &str) -> Option<Entry> {
    entries.iter().find_map(|entry| match entry {
        Entry::Item { label, .. } if format!("{prefix}{label}") == path => Some(entry.clone()),
        Entry::Submenu { label, entries, .. } => {
            find_item(entries, &format!("{prefix}{label} > "), path)
        }
        _ => None,
    })
}

/// The engine returns the result of a script only when the result is a string. So a script returns
/// `JSON.stringify(...)` for other values. This function parses that JSON, or else returns the string.
fn script_value(text: &str) -> Option<Value> {
    Some(serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned())))
}

/// What the system's media controls show as playing: its `title`, and whether it is `playing`. Null when nothing plays,
/// or where the shell cannot read the controls.
#[cfg(target_os = "macos")]
fn now_playing() -> Value {
    use std::ffi::{CStr, c_char};

    use objc2::{
        class, msg_send,
        runtime::{AnyClass, AnyObject},
    };

    // MediaPlayer comes with the bridge, which links it. The class is missing until the bridge loads.
    let Some(center_class) = AnyClass::get(c"MPNowPlayingInfoCenter") else {
        return Value::Null;
    };
    // SAFETY: These are the documented messages of MPNowPlayingInfoCenter, NSDictionary and NSString, on the main
    // thread, which MediaPlayer requires. Each object is checked for null before use.
    unsafe {
        let center: *mut AnyObject = msg_send![center_class, defaultCenter];
        if center.is_null() {
            return Value::Null;
        }
        let info: *mut AnyObject = msg_send![center, nowPlayingInfo];
        if info.is_null() {
            return Value::Null;
        }
        let key: *mut AnyObject =
            msg_send![class!(NSString), stringWithUTF8String: c"title".as_ptr()];
        let title: *mut AnyObject = msg_send![info, objectForKey: key];
        let title = if title.is_null() {
            String::new()
        } else {
            let utf8: *const c_char = msg_send![title, UTF8String];
            if utf8.is_null() {
                String::new()
            } else {
                CStr::from_ptr(utf8).to_string_lossy().into_owned()
            }
        };
        // MPNowPlayingPlaybackStatePlaying.
        let state: usize = msg_send![center, playbackState];
        json!({ "title": title, "playing": state == 1 })
    }
}

#[cfg(not(target_os = "macos"))]
fn now_playing() -> Value {
    Value::Null
}

#[cfg(target_os = "macos")]
fn send_media_command(command: &str) -> Result<(), String> {
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
        sel,
    };

    let center_class = AnyClass::get(c"MPRemoteCommandCenter").ok_or("MediaPlayer is missing")?;
    // SAFETY: These are the documented messages of MPRemoteCommandCenter, on the main thread. The two private ones are
    // checked for first. They take and return what their type encodings say, and a `new` method returns an object that
    // the caller owns.
    unsafe {
        let center: Retained<AnyObject> = msg_send![center_class, sharedCommandCenter];
        let command: Retained<AnyObject> = match command {
            "play" => msg_send![&center, playCommand],
            "pause" => msg_send![&center, pauseCommand],
            "toggle" => msg_send![&center, togglePlayPauseCommand],
            "next" => msg_send![&center, nextTrackCommand],
            "previous" => msg_send![&center, previousTrackCommand],
            _ => return Err(format!("no media command is named {command}")),
        };
        // MediaPlayer gives a disabled command to no one, but this private way in may not check.
        let enabled: bool = msg_send![&command, isEnabled];
        if !enabled {
            return Err("the media command is disabled".to_owned());
        }
        // A real media key goes to the app that the system chose, which may be another one. MediaPlayer has no public
        // way to give a command to this app alone.
        for selector in [
            sel!(newCommandEvent),
            sel!(invokeCommandWithEvent:completion:),
        ] {
            let responds: bool = msg_send![&command, respondsToSelector: selector];
            if !responds {
                return Err(format!("MediaPlayer no longer has {selector}"));
            }
        }
        let event: Retained<AnyObject> = msg_send![&command, newCommandEvent];
        let completion = block2::RcBlock::new(|_status: *mut AnyObject| {});
        let _: () = msg_send![&command, invokeCommandWithEvent: &*event, completion: &*completion];
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn send_media_command(_command: &str) -> Result<(), String> {
    Err("media commands work on macOS only".to_owned())
}

#[cfg(target_os = "macos")]
use super::media_keys::macos::post as post_media_key;

#[cfg(not(target_os = "macos"))]
fn post_media_key(_key: &str) -> Result<(), String> {
    Err("`media_key` works on macOS only".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listening_replaces_only_a_socket_and_lets_only_the_user_connect() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("a.sock");
        drop(listen(&socket).unwrap());
        assert!(socket.exists());
        listen(&socket).expect("the socket of an earlier browser goes");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&socket).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let file = directory.path().join("notes.txt");
        std::fs::write(&file, "keep").unwrap();
        assert!(listen(&file).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep");
    }
}
