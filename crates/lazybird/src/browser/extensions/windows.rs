//! Extensions change the windows and their tabs, as with `tabs.move()` and `windows.create()`. The engine asks, the
//! hub does it as the user would, and the engine hears the answer only after the reports of the windows that changed.

use gpui::{App, Bounds, Context, Pixels, Window, WindowHandle, px};

use crate::browser::{Browser, Privacy, WindowContents};
use crate::{
    engine::{
        ClosedSessionId, ReopenedSession, RequestedWindowState, TabId, TabMove, WindowChange,
        WindowId, WindowRequest, WindowRequestKind,
    },
    hub::{Closed, Hub, OpenedWindowAnswer, WindowForRequest},
};

type RequestResult = Result<Option<WindowId>, String>;

pub fn do_window_request(request: WindowRequest, cx: &mut App) {
    let id = request.id;
    let result = match request.kind {
        WindowRequestKind::MoveTabs(moves) => move_tabs(&moves, cx),
        WindowRequestKind::ActivateTab(tab) => with_window_of(tab, cx, |browser, window, cx| {
            browser.activate_tab(tab, window, cx)
        }),
        WindowRequestKind::SetTabPinned { tab, pinned } => {
            with_window_of(tab, cx, |browser, _, cx| {
                browser.set_tab_pinned(tab, pinned, cx)
            })
        }
        WindowRequestKind::OpenWindow {
            tab,
            urls,
            change,
            private,
            allow_scripts_to_close,
        } => match open_window(
            WindowForRequest {
                answer: OpenedWindowAnswer::WindowRequest(id),
                change,
                allow_scripts_to_close: allow_scripts_to_close && tab.is_none(),
                emptied: None,
            },
            tab,
            urls,
            Privacy::of(private),
            cx,
        ) {
            // The new window answers after its first report.
            Ok(()) => return,
            Err(error) => Err(error),
        },
        WindowRequestKind::ChangeWindow {
            window,
            change,
            draw_attention,
        } => change_window(window, change, draw_attention, cx),
        WindowRequestKind::RemoveWindow(window) => match Hub::global(cx).window(window) {
            // The window answers as it closes, after it reports that it closes.
            Some(handle) => {
                handle
                    .update(cx, |browser, window, _| {
                        browser.close_requests.push(id);
                        window.remove_window();
                    })
                    .ok();
                return;
            }
            None => Err(window_gone()),
        },
    };
    // The windows that changed report when GPUI runs their observers, after this update. So the answer waits for
    // that.
    cx.defer(move |cx| {
        if let Some(engine) = Hub::global(cx).engine() {
            engine.window_request_done(id, result);
        }
    });
}

/// A window reopens as a window. A tab opens in the window that it closed in, or else in the normal window that the user
/// works in or that opened last. With only private windows, the tab stays closed.
pub fn reopen_closed_session_for_extension(
    request: u64,
    session: Option<ClosedSessionId>,
    cx: &mut App,
) {
    if let Some(Closed::Window { .. }) = Hub::global(cx).closed(session)
        && let Some(Closed::Window {
            contents,
            maximized,
        }) = Hub::take_closed(session, cx)
    {
        let request = WindowForRequest {
            answer: OpenedWindowAnswer::ReopenClosedSession(request),
            change: WindowChange {
                state: maximized.then_some(RequestedWindowState::Maximized),
                ..Default::default()
            },
            allow_scripts_to_close: false,
            emptied: None,
        };
        // The new window answers after its first report.
        Hub::open_window_for_request(
            WindowContents::Session(contents),
            Privacy::Normal,
            request,
            cx,
        );
        return;
    }
    let hub = Hub::global(cx);
    let normal_window = hub
        .focused_window()
        .into_iter()
        .chain(hub.handles().into_iter().rev())
        .filter_map(|handle| handle.read(cx).ok())
        .find(|browser| !browser.privacy().is_private())
        .map(|browser| browser.window_id);
    let mut reopened = None;
    if let Some(normal_window) = normal_window
        && let Some(Closed::Tab {
            window: owner,
            index,
            tab,
        }) = Hub::take_closed(session, cx)
    {
        let window = if Hub::global(cx).has_window(owner) {
            owner
        } else {
            normal_window
        };
        Hub::with_browser(window, cx, |browser, window, cx| {
            reopened = browser.reopen_tab(index, tab, window, cx);
        });
    }
    // Extensions get the tab with its place, which the window reports after this update.
    cx.defer(move |cx| {
        if let Some(engine) = Hub::global(cx).engine() {
            engine.closed_session_reopened(request, reopened.map(ReopenedSession::Tab));
        }
    });
}

fn tab_gone() -> String {
    "The tab is gone".into()
}

fn window_gone() -> String {
    "The window is gone".into()
}

/// The window that holds the tab in its tab list.
fn window_of(tab: TabId, cx: &App) -> Option<(WindowId, WindowHandle<Browser>)> {
    let hub = Hub::global(cx);
    hub.window_ids().into_iter().find_map(|id| {
        let handle = hub.window(id)?;
        let browser = handle.read(cx).ok()?;
        browser.tab_index(tab).is_some().then_some((id, handle))
    })
}

fn privacy_of(handle: WindowHandle<Browser>, cx: &App) -> Option<Privacy> {
    handle.read(cx).ok().map(Browser::privacy)
}

/// A tab cannot leave its session, as when the user drags it.
fn check_privacy(tab: Privacy, window: Privacy) -> Result<(), String> {
    match (tab, window) {
        (Privacy::Normal, Privacy::Private) => {
            Err("Cannot move non-private tabs to private window".into())
        }
        (Privacy::Private, Privacy::Normal) => {
            Err("Cannot move private tabs to non-private window".into())
        }
        (Privacy::Normal, Privacy::Normal) | (Privacy::Private, Privacy::Private) => Ok(()),
    }
}

fn with_window_of(
    tab: TabId,
    cx: &mut App,
    f: impl FnOnce(&mut Browser, &mut Window, &mut Context<Browser>),
) -> RequestResult {
    let (_, handle) = window_of(tab, cx).ok_or_else(tab_gone)?;
    handle.update(cx, f).map_err(|_| tab_gone())?;
    Ok(None)
}

fn move_tabs(moves: &[TabMove], cx: &mut App) -> RequestResult {
    // Every tab and window is checked before any tab moves, so that a request that fails moves nothing.
    for tab_move in moves {
        let (_, source) = window_of(tab_move.tab, cx).ok_or_else(tab_gone)?;
        let target = Hub::global(cx)
            .window(tab_move.window)
            .ok_or_else(window_gone)?;
        let (Some(from), Some(to)) = (privacy_of(source, cx), privacy_of(target, cx)) else {
            return Err(window_gone());
        };
        check_privacy(from, to)?;
    }
    for &TabMove { tab, window, index } in moves {
        let Some((source_id, source)) = window_of(tab, cx) else {
            continue;
        };
        if source_id == window {
            source
                .update(cx, |browser, _, cx| browser.place_tab_at(tab, index, cx))
                .ok();
            continue;
        }
        let Some(target) = Hub::global(cx).window(window) else {
            continue;
        };
        // As in other browsers, the tab does not show in the other window, and the window it left shows another tab.
        let moved = source
            .update(cx, |browser, window, cx| {
                browser.detach_tab(tab, window, cx)
            })
            .ok()
            .flatten();
        if let Some(moved) = moved {
            target
                .update(cx, |browser, window, cx| {
                    browser.insert_moved_tab(moved, Some(index));
                    browser.fit_moved_tab_to_groups(tab);
                    if browser.active_tab.is_none() {
                        browser.activate_tab(tab, window, cx);
                    }
                    cx.notify();
                })
                .ok();
        }
    }
    Ok(None)
}

fn open_window(
    mut request: WindowForRequest,
    tab: Option<TabId>,
    urls: Vec<String>,
    privacy: Privacy,
    cx: &mut App,
) -> Result<(), String> {
    let contents = match tab {
        Some(tab) => {
            let (_, source) = window_of(tab, cx).ok_or_else(tab_gone)?;
            check_privacy(privacy_of(source, cx).ok_or_else(tab_gone)?, privacy)?;
            let moved = source
                .update(cx, |browser, window, cx| {
                    let moved = browser.detach_tab(tab, window, cx);
                    // The window keeps no empty window, but it closes only once the new window opened.
                    if browser.tabs.is_empty() {
                        request.emptied = Some(source);
                    }
                    moved
                })
                .ok()
                .flatten()
                .ok_or_else(tab_gone)?;
            WindowContents::Tab(Box::new(moved))
        }
        None if urls.is_empty() => WindowContents::NewTabPage,
        None => WindowContents::Urls(urls),
    };
    Hub::open_window_for_request(contents, privacy, request, cx);
    Ok(())
}

fn change_window(
    window_id: WindowId,
    change: WindowChange,
    draw_attention: bool,
    cx: &mut App,
) -> RequestResult {
    let handle = Hub::global(cx).window(window_id).ok_or_else(window_gone)?;
    handle
        .update(cx, |browser, window, cx| {
            if let Some(preface) = change.title_preface.clone() {
                browser.title_preface = preface;
                cx.notify();
            }
            if let Some(state) = change.state {
                set_window_state(window, state);
            }
            // The bounds apply to a normal window. So a window that is not normal becomes normal, unless the request
            // also gives the state.
            if change.has_bounds() {
                if change.state.is_none() {
                    set_window_state(window, RequestedWindowState::Normal);
                }
                let mut bounds = window.bounds();
                apply_requested_bounds(&mut bounds, &change);
                window.set_bounds(bounds, None);
            }
            if change.focused == Some(true) {
                window.activate_window();
            }
            if draw_attention {
                window.request_attention();
            }
        })
        .map_err(|_| window_gone())?;
    Ok(None)
}

/// The parts of the bounds that the request gives replace those of `bounds`.
pub fn apply_requested_bounds(bounds: &mut Bounds<Pixels>, change: &WindowChange) {
    if let Some(left) = change.left {
        bounds.origin.x = px(left as f32);
    }
    if let Some(top) = change.top {
        bounds.origin.y = px(top as f32);
    }
    if let Some(width) = change.width {
        bounds.size.width = px(width.max(1) as f32);
    }
    if let Some(height) = change.height {
        bounds.size.height = px(height.max(1) as f32);
    }
}

pub fn set_window_state(window: &mut Window, state: RequestedWindowState) {
    match state {
        RequestedWindowState::Normal => {
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            } else if window.is_maximized() {
                // Zooming a zoomed window gives it back its earlier size.
                window.zoom_window();
            }
        }
        RequestedWindowState::Minimized => window.minimize_window(),
        RequestedWindowState::Maximized => {
            if !window.is_maximized() {
                window.zoom_window();
            }
        }
        RequestedWindowState::Fullscreen => {
            if !window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        }
    }
}

impl Browser {
    /// The window answers the request with its first report.
    pub(crate) fn opens_for_request(&mut self, request: WindowForRequest) {
        self.open_request = Some(request.answer);
        self.title_preface = request.change.title_preface.unwrap_or_default();
        self.scripts_may_close_first_tabs = request.allow_scripts_to_close;
    }

    /// Moves the tab to where it ends up at `index`. A pinned tab stays among the pinned tabs, and another tab after
    /// them.
    fn place_tab_at(&mut self, tab: TabId, index: usize, cx: &mut Context<Self>) {
        let pinned = self.tab_is_pinned(tab);
        self.move_tab(tab, |tabs| {
            let pinned_count = tabs.iter().take_while(|other| other.pinned).count();
            if pinned {
                index.min(pinned_count)
            } else {
                index.max(pinned_count)
            }
        });
        self.fit_moved_tab_to_groups(tab);
        cx.notify();
    }

    /// The tabs of a group stay next to each other. So a moved tab joins the group that it lands in, stays in its own
    /// group at the group's edge, and leaves its group elsewhere.
    fn fit_moved_tab_to_groups(&mut self, tab: TabId) {
        let Some(index) = self.tab_index(tab) else {
            return;
        };
        let group_at = |at: Option<usize>| {
            at.and_then(|at| self.tabs.get(at))
                .and_then(|neighbor| neighbor.group)
        };
        let before = group_at(index.checked_sub(1));
        let after = group_at(Some(index + 1));
        let own = self.tabs[index].group;
        self.tabs[index].group = if before.is_some() && before == after {
            before
        } else if own.is_some() && (own == before || own == after) {
            own
        } else {
            None
        };
        self.prune_groups();
    }
}
