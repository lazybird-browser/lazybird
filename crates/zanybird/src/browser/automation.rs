//! A channel through which a program drives the running browser, for the end-to-end tests in `crates/zanybird/tests/`
//! and for a person who drives it by hand. It is off unless `ZANYBIRD_AUTOMATION_SOCKET` names a Unix socket, which
//! the browser listens on.
//!
//! Each request is a JSON object on a line of its own, with an `id`, which the reply on its line repeats. A reply has
//! `ok` and the request's result, or `error`. Requests go to the window that the user works in.
//!
//! - `{"op": "state"}` describes the window: its tabs, what shows over the page, and where the page is in the window.
//! - `{"op": "events"}` returns the names of the engine's events since the last time it was asked, for waiting on one.
//! - `{"op": "action", "name": "zanybird::ViewSource"}` dispatches an action, as its key binding would.
//! - `{"op": "eval", "script": "document.title"}` runs a script in the active tab's page and returns what it came to.
//! - `{"op": "click_page", "selector": "#go"}` clicks the middle of the element in the active tab's page, with the
//!   mouse events that a click over the page sends the engine.
//! - `{"op": "menu", "item": "Mute Tab"}` picks the item of the open menu. `{"op": "tab_menu"}` opens the active tab's.
//! - `{"op": "answer", "prompt": "external_url", "accept": false}` answers what the page asks, as its buttons do.
//! - `{"op": "site_settings"}` opens the panel of the active tab's site settings, as its button does, and with
//!   `"menu": "autoplay"` opens the panel's autoplay menu too, as the panel's button does.
//! - `{"op": "page_screenshot", "action": "start"}` starts a screenshot of the page, as the toolbar's button does.
//!   `"visible"` and `"full_page"` save all of what shows or the whole page, and `"copy"`, `"download"` and `"cancel"`
//!   do what the buttons of the selection or the picture do. `state` says what the screenshot shows under
//!   `screenshot`: its `stage`, the `size` of its picture in device pixels, and the `selection` in points of the page.
//!
//! These give the window input as a user would, at positions of the window's content in points from its top left:
//!
//! - `{"op": "mouse", "action": "click", "x": 10, "y": 20}` posts a mouse button's events to the window, which AppKit
//!   delivers as it delivers a user's. `action` is `click`, `down`, `up`, `drag` or `move`; `button` is `left` or
//!   `right`; `count` makes a click a double click; `modifiers` lists the keys held, of `shift`, `control`, `alt` and
//!   `command`. AppKit hands a view only the moves that its tracking areas see the pointer make, so a move goes to
//!   GPUI's window, as AppKit's would.
//!
//! These go to GPUI's window as AppKit's events would, since AppKit can't be given them. Each moves the pointer to
//! where it happens first, as a touchpad's gesture happens where the pointer is:
//!
//! - `{"op": "scroll", "x": 10, "y": 20, "dy": -100, "steps": 1}` scrolls by pixels, as a touchpad does, by `dx`
//!   and `dy` each step. Negative deltas move the content up and left, as fingers moving that way do.
//! - `{"op": "pinch", "x": 10, "y": 20, "steps": 5, "delta": 0.1}` pinches, each step by `delta`, which grows
//!   when positive.
//! - `{"op": "key", "keys": "cmd-l"}` presses the keystrokes, which are separated by spaces, and
//!   `{"op": "type", "text": "hello"}` types the text.
//!
//! An input request answers once the window has drawn what it changed, or after a second when the window doesn't draw.
//!
//! - `{"op": "resize", "width": 900, "height": 600, "steps": 10}` resizes the window in steps, a frame apart, as a
//!   drag of its corner would, keeping its top left where it is.
//! - `{"op": "activate"}` brings the window to the front.
//! - `{"op": "screenshot", "path": "/tmp/a.png"}` writes a PNG of the window as the screen shows it. The remote
//!   layers that show the pages show blank in it, so the browser has to run with `ZANYBIRD_COPY_FRAMES=1` for it to
//!   show the page. A window that isn't on screen may show a frame from before it went off.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::{UnixListener, UnixStream},
    sync::Arc,
    time::Duration,
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    App, AppContext as _, AsyncApp, Context, Keystroke, OperatingSystem, PinchEvent, PlatformInput,
    ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, Window, point, px,
};
use objc2_core_foundation::{CGPoint, CGRect};
use parking_lot::Mutex;
use serde_json::{Value, json};

use self::appkit::{ModifierFlags, MouseEventKind};
use super::{Browser, page_dialogs::PageDialog, page_popups::Entry};
use crate::{
    engine::{EngineEvent, PasskeyAnswer, PermissionOutcome},
    hub::Hub,
};

mod appkit;

/// The names of the engine's events, oldest first, which `events` hands out.
#[derive(Default)]
pub struct EventLog(Mutex<Vec<String>>);

impl EventLog {
    fn record(&self, event: &EngineEvent) {
        // NB: Frames come too often to keep, and say nothing that a test checks.
        if matches!(event, EngineEvent::FrameReady(_)) {
            return;
        }
        let name = format!("{event:?}");
        let name = name
            .split(['(', ' ', '{'])
            .next()
            .unwrap_or_default()
            .to_owned();
        self.0.lock().push(name);
    }
}

/// The channel, while it runs.
pub struct Automation {
    events: Arc<EventLog>,
    /// The scripts that `eval` waits on, by the request number that their result comes with.
    scripts: Mutex<Vec<(u64, futures::channel::oneshot::Sender<Option<String>>)>>,
}

impl gpui::Global for Automation {}

struct Request {
    line: String,
    reply: std::sync::mpsc::Sender<String>,
}

impl Automation {
    /// Listens on the socket that `ZANYBIRD_AUTOMATION_SOCKET` names, if it names one.
    pub fn start(cx: &mut App) {
        let Some(path) = std::env::var_os("ZANYBIRD_AUTOMATION_SOCKET") else {
            return;
        };
        std::fs::remove_file(&path).ok();
        let listener = match UnixListener::bind(&path) {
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

        // NB: The socket blocks, so a thread of its own reads it and hands each request to the foreground.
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

    /// Notes the engine's event, if the channel runs.
    pub fn record(event: &EngineEvent, cx: &App) {
        if let Some(automation) = cx.try_global::<Self>() {
            automation.events.record(event);
        }
    }

    /// Hands a script's result to the `eval` that waits on it, which takes it from the browser.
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

/// Reads the requests of one connection, and writes their replies, in order.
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
        Some("mouse" | "scroll" | "pinch" | "key" | "type" | "activate") => {
            let result = cx.update(|cx| on_browser(&request, cx));
            // NB: What the input changed shows, and takes the next input, once the window has drawn it: a field that
            // takes the keyboard takes typing once it has painted.
            if result.is_ok() {
                next_frame(cx).await;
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

/// Does a request to the browser of the window that the user works in.
fn on_browser(request: &Value, cx: &mut App) -> Result<Value, String> {
    let op = request["op"].as_str().unwrap_or_default();
    if op == "events" {
        let events = cx
            .try_global::<Automation>()
            .map(|automation| std::mem::take(&mut *automation.events.0.lock()))
            .unwrap_or_default();
        return Ok(json!({ "events": events }));
    }
    let handle = Hub::global(cx)
        .focused_window()
        .ok_or("no browser window is open")?;
    // NB: Input reaches the browser through the window, which updates it, so the browser isn't updated meanwhile.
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
            "tab_menu" => {
                let tab = browser.active_tab.ok_or("no tab is active")?;
                browser.show_tab_menu(tab, window, cx);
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
            "page_screenshot" => request["action"]
                .as_str()
                .ok_or_else(|| "the action is missing".to_owned())
                .and_then(|action| browser.automation_screenshot_action(action, window, cx))
                .map(|()| Value::Null),
            "menu" => browser.automation_choose_menu_item(request, window, cx),
            "answer" => browser.automation_answer(request, window, cx),
            _ => Err(format!("no op {op:?}")),
        })
        .map_err(|error| format!("{error:#}"))?
}

/// Does a request that gives the window input, or returns `None` for a request that isn't one.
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
                        position: point(px(position.x as f32), px(position.y as f32)),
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
            let position = point(px(position.x as f32), px(position.y as f32));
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
        "key" => (|| {
            let keys = request["keys"].as_str().ok_or("the keys are missing")?;
            let keystrokes = keys
                .split_whitespace()
                .map(|key| {
                    Keystroke::parse_with_os(key, OperatingSystem::Mac)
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
            let (width, height) = appkit::capture(&*appkit::ns_window(window)?, path)?;
            Ok(json!({ "width": width, "height": height }))
        })(),
        _ => return None,
    };
    Some(result)
}

/// Moves the pointer to the position, as the scroll and pinch of a touchpad find it there.
fn move_pointer(position: CGPoint, modifiers: gpui::Modifiers, window: &mut Window, cx: &mut App) {
    window.dispatch_event(
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position: point(px(position.x as f32), px(position.y as f32)),
            pressed_button: None,
            modifiers,
        }),
        cx,
    );
}

/// The request's position in the window's content, in points from its top left.
fn position(request: &Value) -> Result<CGPoint, String> {
    match (request["x"].as_f64(), request["y"].as_f64()) {
        (Some(x), Some(y)) => Ok(CGPoint::new(x, y)),
        _ => Err("the position is missing".into()),
    }
}

fn post_mouse(request: &Value, window: &mut Window, cx: &mut App) -> Result<Value, String> {
    let position = position(request)?;
    let modifier_names = || {
        request["modifiers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    };
    let action = request["action"].as_str().unwrap_or("click");
    if action == "move" {
        // NB: AppKit hands a view only the moves that its tracking areas see the pointer make, so a move goes to GPUI's
        // window, as AppKit's would.
        let mut modifiers = gpui::Modifiers::default();
        for name in modifier_names() {
            match name {
                "shift" => modifiers.shift = true,
                "control" => modifiers.control = true,
                "alt" => modifiers.alt = true,
                "command" => modifiers.platform = true,
                other => return Err(format!("no modifier {other:?}")),
            }
        }
        move_pointer(position, modifiers, window, cx);
        return Ok(Value::Null);
    }
    let right = match request["button"].as_str().unwrap_or("left") {
        "left" => false,
        "right" => true,
        other => return Err(format!("no button {other:?}")),
    };
    let modifiers = ModifierFlags::from_names(modifier_names())?;
    let (down, up) = if right {
        (MouseEventKind::RightDown, MouseEventKind::RightUp)
    } else {
        (MouseEventKind::LeftDown, MouseEventKind::LeftUp)
    };
    let events: Vec<(MouseEventKind, isize)> = match action {
        "click" => {
            let count = request["count"].as_u64().unwrap_or(1).max(1) as isize;
            (1..=count)
                .flat_map(|count| [(down, count), (up, count)])
                .collect()
        }
        "down" => vec![(down, 1)],
        "up" => vec![(up, 1)],

        "drag" => vec![(MouseEventKind::LeftDragged, 1)],
        other => return Err(format!("no mouse action {other:?}")),
    };
    let ns_window = appkit::ns_window(window)?;
    for (kind, count) in events {
        appkit::post_mouse(&ns_window, kind, position, count, modifiers);
    }
    Ok(Value::Null)
}

/// Waits until the window that the user works in draws its next frame, or briefly when it doesn't draw, as when it's
/// hidden.
async fn next_frame(cx: &mut AsyncApp) {
    let (sender, receiver) = futures::channel::oneshot::channel();
    let scheduled = cx.update(|cx| {
        let handle = Hub::global(cx).focused_window()?;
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

/// Resizes the window in steps, a frame apart, and answers once it has its new size.
async fn resize(request: &Value, cx: &mut AsyncApp) -> Result<Value, String> {
    let (Some(width), Some(height)) = (request["width"].as_f64(), request["height"].as_f64())
    else {
        return Err("the size is missing".into());
    };
    let steps = request["steps"].as_u64().unwrap_or(1).max(1);
    let ns_window = cx.update(|cx| {
        let handle = Hub::global(cx)
            .focused_window()
            .ok_or("no browser window is open")?;
        cx.update_window(handle.into(), |_, window, _| appkit::ns_window(window))
            .map_err(|error| format!("{error:#}"))?
    })?;
    let start = appkit::frame(&ns_window);
    let top = start.origin.y + start.size.height;
    for step in 1..=steps {
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
        let t = step as f64 / steps as f64;
        let mut frame: CGRect = start;
        frame.size.width = start.size.width + (width - start.size.width) * t;
        frame.size.height = start.size.height + (height - start.size.height) * t;
        frame.origin.y = top - frame.size.height;
        appkit::set_frame(&ns_window, frame);
    }
    Ok(Value::Null)
}

/// Runs a script in the active tab's page, and waits for what it came to.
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
                let (Some(engine), Some(tab)) = (browser.engine.clone(), browser.active_tab) else {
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
                    "loading": tab.is_loading,
                    "pinned": tab.pinned,
                    "muted": tab.muted,
                    "engine_muted": tab.engine_muted,
                    "playing_audio": tab.indicators.playing_audio,
                    "zoom": tab.zoom,

                })
            })
            .collect();
        let tab = self.active_tab();
        let dialog = tab
            .and_then(|tab| tab.dialog.as_ref())
            .map(|dialog| match dialog {
                PageDialog::Message { kind, message, .. } => {
                    json!({ "kind": format!("{kind:?}"), "message": message.as_ref() })
                }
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
        json!({
            "window": self.window_id,
            "private": self.privacy.is_private(),
            "active_tab": self.active_tab,
            "tabs": tabs,
            "dialog": dialog,
            "passkey": passkey,
            "permission": permission,
            "paste_prompt": self.paste_prompt.as_ref().map(|prompt| json!({ "enabled": prompt.enabled() })),
            "tooltip": self.tooltip.as_ref().and_then(|bubble| bubble.shown_text()),
            "validation_message": self.validation_message.as_ref().and_then(|bubble| bubble.shown_text()),
            "notice": self.notice_message(),
            "menu": menu,
            "devtools_port": Hub::global(cx).devtools_port(),
            "page": page,
            "bookmarks_bar": self.shows_bookmarks_bar(),
            "site_settings": self.automation_site_settings(),
            "screenshot": self.automation_screenshot(),
            "scale_factor": window.scale_factor(),
            "size": [window.viewport_size().width.as_f32(), window.viewport_size().height.as_f32()],
        })
    }

    /// What the panel of the site's settings shows, if it shows.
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

    /// Clicks the middle of the element that the selector picks in the active tab's page.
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
        // NB: The page says where the element is in CSS pixels of the viewport, which a click sends in device pixels.
        let selector_json = serde_json::to_string(selector).unwrap_or_default();
        let script = format!(
            "(() => {{ const e = document.querySelector({selector_json}); if (!e) return null; e.scrollIntoView({{block: 'center'}}); const r = e.getBoundingClientRect(); return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2, devicePixelRatio]); }})()"
        );
        self.next_script_request += 1;
        let id = self.next_script_request;
        let (sender, receiver) = futures::channel::oneshot::channel();
        cx.global::<Automation>().scripts.lock().push((id, sender));
        engine.evaluate(tab, id, &script);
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
            let (x, y) = (x * ratio, y * ratio);
            let button = if right {
                ladybird_sys::ZB_BUTTON_SECONDARY
            } else {
                ladybird_sys::ZB_BUTTON_PRIMARY
            };
            for (kind, buttons) in [
                (ladybird_sys::ZB_MOUSE_MOVE, 0),
                (ladybird_sys::ZB_MOUSE_DOWN, button),
                (ladybird_sys::ZB_MOUSE_UP, 0),
            ] {
                engine.mouse_event(
                    tab,
                    &ladybird_sys::ZbMouseEvent {
                        r#type: kind,
                        x,
                        y,
                        button: if kind == ladybird_sys::ZB_MOUSE_MOVE {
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
        })
        .detach();
        Ok(Value::Null)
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
        self.close_page_popup(cx);
        // NB: The item updates the browser itself, as it does from the menu, so it runs once this update is over.
        let handle = window.window_handle();
        cx.defer(move |cx| {
            handle.update(cx, |_, window, cx| on_click(window, cx)).ok();
        });
        Ok(Value::Null)
    }

    /// Answers what the active tab's page asks, as the prompt's buttons do.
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
                self.answer_passkey_prompt(tab, answer, window, cx);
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

fn menu_labels(entries: &[Entry], prefix: &str) -> Vec<String> {
    let mut labels = Vec::new();
    for entry in entries {
        match entry {
            Entry::Item { label, .. } => labels.push(format!("{prefix}{label}")),
            Entry::Submenu(label, entries) => {
                labels.extend(menu_labels(entries, &format!("{prefix}{label} > ")))
            }
            Entry::Label(_) | Entry::Custom(_) | Entry::Separator => {}
        }
    }
    labels
}

fn find_item(entries: &[Entry], prefix: &str, path: &str) -> Option<Entry> {
    entries.iter().find_map(|entry| match entry {
        Entry::Item { label, .. } if format!("{prefix}{label}") == path => Some(entry.clone()),
        Entry::Submenu(label, entries) => find_item(entries, &format!("{prefix}{label} > "), path),
        _ => None,
    })
}

/// What a script came to, which the engine hands back only when it is a string: the JSON that the string holds, as a
/// script that returns `JSON.stringify(...)` gives, or else the string itself.
fn script_value(text: &str) -> Option<Value> {
    Some(serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned())))
}
