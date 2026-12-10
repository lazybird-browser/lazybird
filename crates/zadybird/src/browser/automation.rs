//! A channel through which a program drives the running browser, for the end-to-end tests in `crates/zadybird/tests/`.
//! It is off unless `ZADYBIRD_AUTOMATION_SOCKET` names a Unix socket, which the browser listens on.
//!
//! Each request is a JSON object on a line of its own, with an `id`, which the reply on its line repeats. A reply has
//! `ok` and the request's result, or `error`. Requests go to the window that the user works in.
//!
//! - `{"op": "state"}` describes the window: its tabs, and what shows over the page.
//! - `{"op": "events"}` returns the names of the engine's events since the last time it was asked, for waiting on one.
//! - `{"op": "action", "name": "zadybird::ViewSource"}` dispatches an action, as its key binding would.
//! - `{"op": "eval", "script": "document.title"}` runs a script in the active tab's page and returns what it came to.
//! - `{"op": "click_page", "selector": "#go"}` clicks the middle of the element in the active tab's page, with the
//!   mouse events that a click over the page sends the engine.
//! - `{"op": "menu", "item": "Mute Tab"}` picks the item of the open menu. `{"op": "tab_menu"}` opens the active tab's.
//! - `{"op": "answer", "prompt": "external_url", "accept": false}` answers what the page asks, as its buttons do.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::{UnixListener, UnixStream},
    sync::Arc,
    time::Duration,
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{App, AsyncApp, Context, Window};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{Browser, page_dialogs::PageDialog, page_popups::Entry};
use crate::{
    engine::{EngineEvent, PasskeyAnswer, PermissionOutcome},
    hub::Hub,
};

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
    /// Listens on the socket that `ZADYBIRD_AUTOMATION_SOCKET` names, if it names one.
    pub fn start(cx: &mut App) {
        let Some(path) = std::env::var_os("ZADYBIRD_AUTOMATION_SOCKET") else {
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
    handle
        .update(cx, |browser, window, cx| match op {
            "state" => Ok(browser.automation_state(cx)),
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
            "menu" => browser.automation_choose_menu_item(request, window, cx),
            "answer" => browser.automation_answer(request, window, cx),
            _ => Err(format!("no op {op:?}")),
        })
        .map_err(|error| format!("{error:#}"))?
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
    fn automation_state(&self, cx: &mut Context<Self>) -> Value {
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
        })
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
