use super::*;

pub(super) unsafe extern "C" fn on_activate_tab(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ActivateTab(tab));
}

pub(super) unsafe extern "C" fn on_tab_successor_changed(
    context: *mut c_void,
    tab: TabId,
    successor: TabId,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabSuccessor {
        tab,
        successor: (successor != 0).then_some(successor),
    });
}

pub(super) unsafe extern "C" fn on_window_request(
    context: *mut c_void,
    request: *const sys::LbWindowRequest,
) {
    // SAFETY: The engine calls back with its context and a request whose moves and URLs are valid for the call.
    let (shared, request) = unsafe { (shared(context), &*request) };
    // SAFETY: As above.
    let moves = unsafe { slice_or_empty(request.moves, request.move_count) };
    // SAFETY: As above.
    let urls = unsafe { slice_or_empty(request.urls, request.url_count) }
        .iter()
        // SAFETY: As above.
        .filter_map(|url| unsafe { lb_string(*url) })
        .collect();
    let change = WindowChange {
        focused: request.has_focused.then_some(request.focused),
        state: request.has_state.then_some(match request.state {
            sys::LB_WINDOW_STATE_MINIMIZED => RequestedWindowState::Minimized,
            sys::LB_WINDOW_STATE_MAXIMIZED => RequestedWindowState::Maximized,
            sys::LB_WINDOW_STATE_FULLSCREEN => RequestedWindowState::Fullscreen,
            _ => RequestedWindowState::Normal,
        }),
        left: request.has_left.then_some(request.left),
        top: request.has_top.then_some(request.top),
        width: request.has_width.then_some(request.width),
        height: request.has_height.then_some(request.height),
        title_preface: request
            .has_title_preface
            // SAFETY: As above.
            .then(|| unsafe { lb_string(request.title_preface) }.unwrap_or_default()),
    };
    let kind = match request.kind {
        sys::LB_WINDOW_REQUEST_MOVE_TABS => WindowRequestKind::MoveTabs(
            moves
                .iter()
                .map(|tab_move| TabMove {
                    tab: tab_move.tab,
                    window: tab_move.window,
                    index: tab_move.index as usize,
                })
                .collect(),
        ),
        sys::LB_WINDOW_REQUEST_ACTIVATE_TAB => WindowRequestKind::ActivateTab(request.tab),
        sys::LB_WINDOW_REQUEST_SET_TAB_PINNED => WindowRequestKind::SetTabPinned {
            tab: request.tab,
            pinned: request.pinned,
        },
        sys::LB_WINDOW_REQUEST_OPEN_WINDOW => WindowRequestKind::OpenWindow {
            tab: (request.tab != 0).then_some(request.tab),
            urls,
            change,
            private: request.is_private,
            allow_scripts_to_close: request.allow_scripts_to_close,
        },
        sys::LB_WINDOW_REQUEST_CHANGE_WINDOW => WindowRequestKind::ChangeWindow {
            window: request.window,
            change,
            draw_attention: request.draw_attention,
        },
        sys::LB_WINDOW_REQUEST_REMOVE_WINDOW => WindowRequestKind::RemoveWindow(request.window),
        kind => {
            let error = format!("The browser cannot do request {kind}");
            // SAFETY: The error is valid for the call. The call copies it.
            unsafe {
                sys::lb_window_request_done(request.id, error.as_ptr().cast(), error.len(), 0)
            };
            return;
        }
    };
    shared.send(EngineEvent::WindowRequest(WindowRequest {
        id: request.id,
        kind,
    }));
}

pub(super) unsafe extern "C" fn on_tab_opened(
    context: *mut c_void,
    tab: TabId,
    opener: TabId,
    window: WindowId,
    activate: bool,
    is_private: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabOpened {
        tab,
        opener: (opener != 0).then_some(opener),
        window: (window != 0).then_some(window),
        activate,
        is_private,
    });
}

pub(super) unsafe extern "C" fn on_tab_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.frames.lock().remove(&tab);
    shared.send(EngineEvent::TabClosed(tab));
}

pub(super) unsafe extern "C" fn on_close_answered(
    context: *mut c_void,
    tab: TabId,
    may_close: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::CloseAnswered { tab, may_close });
}

pub(super) unsafe extern "C" fn on_show_tab(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ShowTab(tab));
}

pub(super) unsafe extern "C" fn on_tab_discarded(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.frames.lock().remove(&tab);
    shared.send(EngineEvent::TabDiscarded(tab));
}

pub(super) unsafe extern "C" fn on_remote_layer_changed(
    context: *mut c_void,
    window: WindowId,
    pane: u32,
    context_id: u32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let context_id = NonZeroU32::new(context_id);
    shared.send(match pane {
        sys::LB_PANE_SPLIT => EngineEvent::SplitLayerChanged(window, context_id),
        sys::LB_PANE_EXTENSION_POPUP => EngineEvent::ExtensionPopupLayerChanged(window, context_id),
        sys::LB_PANE_EXTENSION_SIDEBAR => {
            EngineEvent::ExtensionSidebarLayerChanged(window, context_id)
        }
        _ => EngineEvent::RemoteLayerChanged(window, context_id),
    });
}

pub(super) unsafe extern "C" fn on_reopen_closed_session(
    context: *mut c_void,
    request: u64,
    closed_session: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ReopenClosedSession {
        request,
        session: (closed_session != 0).then_some(closed_session),
    });
}

pub(super) unsafe extern "C" fn on_forget_closed_session(
    context: *mut c_void,
    request: u64,
    closed_session: u64,
    is_window: bool,
    window: WindowId,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ForgetClosedSession {
        request,
        session: closed_session,
        kind: if is_window {
            ClosedSessionKind::Window
        } else {
            ClosedSessionKind::Tab {
                window: (window != 0).then_some(window),
            }
        },
    });
}
