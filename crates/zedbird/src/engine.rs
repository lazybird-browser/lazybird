//! A safe handle to the Ladybird engine, which runs on a dedicated thread of its own.
//!
//! Commands go to the engine through [`Engine`], from any thread. What the engine reports comes back as
//! [`EngineEvent`]s, in order, except for frames: a tab's newest frame waits in a slot until the shell takes it with
//! [`Engine::take_frame`], so that a shell that falls behind skips frames instead of queueing them.

use std::{
    collections::HashMap,
    ffi::{CString, c_char, c_void},
    num::NonZeroU32,
    path::PathBuf,
    slice,
    sync::Arc,
};

use anyhow::{Context as _, Result};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{App, CursorStyle};
use ladybird_sys as sys;
use parking_lot::Mutex;

pub type TabId = sys::ZbTabId;

#[derive(Debug)]
pub enum EngineEvent {
    Ready(Result<(), String>),
    /// The engine stopped, with this exit code.
    Stopped(i32),
    /// The engine opened a tab for a page, as for a link with `target=_blank`.
    TabOpened {
        tab: TabId,
        opener: Option<TabId>,
        activate: bool,
    },
    TabClosed(TabId),
    TitleChanged(TabId, String),
    UrlChanged(TabId, String),
    LoadingChanged(TabId, bool),
    NavigationChanged {
        tab: TabId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// A new frame of the tab waits in its slot.
    FrameReady(TabId),
    FaviconChanged(TabId, Option<Frame>),
    CursorChanged(TabId, CursorStyle),
    LinkHovered(TabId, Option<String>),
    /// The CoreAnimation context that the active tab's frames are committed into, or `None` when the frames come
    /// through [`EngineEvent::FrameReady`] instead.
    RemoteLayerChanged(Option<NonZeroU32>),
}

/// Tightly packed BGRA pixels with straight alpha, as GPUI paints them.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub device_pixel_ratio: f32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Frame({}x{} at {}x)",
            self.width, self.height, self.device_pixel_ratio
        )
    }
}

/// What the engine's callbacks reach, which lives as long as the engine runs.
struct Shared {
    events: UnboundedSender<EngineEvent>,
    frames: Mutex<HashMap<TabId, Frame>>,
}

impl Shared {
    fn send(&self, event: EngineEvent) {
        // The shell is gone once nothing receives, and the engine stops right after.
        self.events.unbounded_send(event).ok();
    }
}

#[derive(Clone)]
pub struct Engine {
    shared: Arc<Shared>,
}

/// A position or size of the page, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSize {
    pub width: u32,
    pub height: u32,
}

impl Engine {
    /// Starts the engine, which reports [`EngineEvent::Ready`] once it can take commands.
    pub fn start(cx: &App) -> Result<(Self, UnboundedReceiver<EngineEvent>)> {
        let profile_directory = profile_directory()?;
        std::fs::create_dir_all(&profile_directory).with_context(|| {
            format!(
                "creating the profile directory {}",
                profile_directory.display()
            )
        })?;

        let (sender, receiver) = unbounded();
        let shared = Arc::new(Shared {
            events: sender,
            frames: Mutex::new(HashMap::new()),
        });

        let app_directory = CString::new(sys::LADYBIRD_APP_DIRECTORY)
            .context("the Ladybird directory has a NUL")?;
        let profile_directory =
            CString::new(profile_directory.into_os_string().into_encoded_bytes())
                .context("the profile directory has a NUL")?;
        let extra_arguments: Vec<CString> = std::env::var("ZEDBIRD_LADYBIRD_ARGS")
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|argument| CString::new(argument).ok())
            .collect();

        let context = Arc::into_raw(shared.clone()) as usize;
        cx.background_executor()
            .dedicated()
            .name("ladybird")
            .spawn(move |_| async move {
                let extra_argument_pointers: Vec<*const c_char> = extra_arguments
                    .iter()
                    .map(|argument| argument.as_ptr())
                    .collect();
                let config = sys::ZbConfig {
                    ladybird_app_directory: app_directory.as_ptr(),
                    profile_directory: profile_directory.as_ptr(),
                    extra_arguments: extra_argument_pointers.as_ptr(),
                    extra_argument_count: extra_argument_pointers.len(),
                };
                let callbacks = callbacks(context as *mut c_void);
                // SAFETY: The config's strings and the context outlive the call, which only returns once the engine
                // has stopped and will not call back again.
                let exit_code = unsafe { sys::zb_engine_run(&config, &callbacks) };
                // SAFETY: The context came from Arc::into_raw above, and the engine no longer uses it.
                let shared = unsafe { Arc::from_raw(context as *const Shared) };
                shared.send(EngineEvent::Stopped(exit_code));
            })
            .detach();

        Ok((Self { shared }, receiver))
    }

    pub fn allocate_tab_id(&self) -> TabId {
        sys::zb_allocate_tab_id()
    }

    /// Opens a tab that loads `text`, a URL or a search, or the new tab page when it is empty.
    pub fn create_tab(
        &self,
        tab: TabId,
        text: &str,
        size: DeviceSize,
        scale_factor: f32,
        active: bool,
    ) {
        // SAFETY: The text is valid for the call, which copies it.
        unsafe {
            sys::zb_tab_create(
                tab,
                text.as_ptr().cast(),
                text.len(),
                size.width,
                size.height,
                scale_factor as f64,
                active,
            )
        };
    }

    pub fn close_tab(&self, tab: TabId) {
        self.shared.frames.lock().remove(&tab);
        sys::zb_tab_close(tab);
    }

    pub fn set_tab_active(&self, tab: TabId, active: bool) {
        sys::zb_tab_set_active(tab, active);
    }

    pub fn set_tab_focused(&self, tab: TabId, focused: bool) {
        sys::zb_tab_set_focused(tab, focused);
    }

    pub fn resize_tab(&self, tab: TabId, size: DeviceSize, scale_factor: f32) {
        sys::zb_tab_resize(tab, size.width, size.height, scale_factor as f64);
    }

    pub fn load(&self, tab: TabId, text: &str) {
        // SAFETY: The text is valid for the call, which copies it.
        unsafe { sys::zb_tab_load(tab, text.as_ptr().cast(), text.len()) };
    }

    pub fn go_back(&self, tab: TabId) {
        sys::zb_tab_go_back(tab);
    }

    pub fn go_forward(&self, tab: TabId) {
        sys::zb_tab_go_forward(tab);
    }

    pub fn reload(&self, tab: TabId) {
        sys::zb_tab_reload(tab);
    }

    pub fn stop(&self, tab: TabId) {
        sys::zb_tab_stop(tab);
    }

    pub fn zoom(&self, tab: TabId, zoom: Zoom) {
        let zoom = match zoom {
            Zoom::In => sys::ZB_ZOOM_IN,
            Zoom::Out => sys::ZB_ZOOM_OUT,
            Zoom::Reset => sys::ZB_ZOOM_RESET,
        };
        sys::zb_tab_zoom(tab, zoom);
    }

    pub fn edit(&self, tab: TabId, command: EditCommand) {
        let command = match command {
            EditCommand::Cut => sys::ZB_EDIT_CUT,
            EditCommand::Copy => sys::ZB_EDIT_COPY,
            EditCommand::Paste => sys::ZB_EDIT_PASTE,
            EditCommand::SelectAll => sys::ZB_EDIT_SELECT_ALL,
            EditCommand::Undo => sys::ZB_EDIT_UNDO,
            EditCommand::Redo => sys::ZB_EDIT_REDO,
        };
        sys::zb_tab_edit(tab, command);
    }

    pub fn mouse_event(&self, tab: TabId, event: &sys::ZbMouseEvent) {
        // SAFETY: The event is valid for the call, which copies it.
        unsafe { sys::zb_tab_mouse_event(tab, event) };
    }

    /// Sends a key to the page: `key` as GPUI names it, and the text it types.
    pub fn key_event(
        &self,
        tab: TabId,
        kind: KeyEventKind,
        key: &str,
        text: Option<&str>,
        modifiers: u32,
        repeat: bool,
    ) {
        let text = text.unwrap_or_default();
        let event = sys::ZbKeyEvent {
            r#type: match kind {
                KeyEventKind::Down => sys::ZB_KEY_DOWN,
                KeyEventKind::Up => sys::ZB_KEY_UP,
            },
            modifiers,
            repeat,
            key: key.as_ptr().cast(),
            key_length: key.len(),
            text: text.as_ptr().cast(),
            text_length: text.len(),
        };
        // SAFETY: The event and its strings are valid for the call, which copies them.
        unsafe { sys::zb_tab_key_event(tab, &event) };
    }

    /// The tab's newest frame, if it sent one since the last time this was called.
    pub fn take_frame(&self, tab: TabId) -> Option<Frame> {
        self.shared.frames.lock().remove(&tab)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

#[derive(Clone, Copy, Debug)]
pub enum EditCommand {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug)]
pub enum KeyEventKind {
    Down,
    Up,
}

/// Stops the engine, if it runs, which ends its helper processes.
pub fn quit() {
    sys::zb_engine_quit();
}

pub fn profile_directory() -> Result<PathBuf> {
    if let Some(directory) = std::env::var_os("ZEDBIRD_PROFILE_DIR") {
        return Ok(PathBuf::from(directory));
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/Application Support/Zedbird/Profile"))
}

fn callbacks(context: *mut c_void) -> sys::ZbCallbacks {
    sys::ZbCallbacks {
        context,
        ready: on_ready,
        tab_opened: on_tab_opened,
        tab_closed: on_tab_closed,
        title_changed: on_title_changed,
        url_changed: on_url_changed,
        loading_changed: on_loading_changed,
        navigation_changed: on_navigation_changed,
        frame: on_frame,
        favicon_changed: on_favicon_changed,
        cursor_changed: on_cursor_changed,
        link_hovered: on_link_hovered,
        remote_layer_changed: on_remote_layer_changed,
    }
}

/// # Safety
///
/// `context` must be the pointer to [`Shared`] that [`Engine::start`] passed to the engine.
unsafe fn shared<'a>(context: *mut c_void) -> &'a Shared {
    // SAFETY: The caller passes the context the engine was started with, which outlives the engine.
    unsafe { &*(context as *const Shared) }
}

/// # Safety
///
/// `characters` must point to `length` bytes, or be null.
unsafe fn string(characters: *const c_char, length: usize) -> Option<String> {
    if characters.is_null() {
        return None;
    }
    // SAFETY: The caller passes `length` valid bytes.
    let bytes = unsafe { slice::from_raw_parts(characters.cast::<u8>(), length) };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// Copies `height` rows of `width` BGRA pixels, `stride` bytes apart, into a tightly packed buffer.
///
/// # Safety
///
/// `bgra` must point to `height` rows of at least `width * 4` bytes, `stride` bytes apart.
unsafe fn copy_pixels(
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
) -> Vec<u8> {
    let row_length = width as usize * 4;
    let height = height as usize;
    let mut pixels = Vec::with_capacity(row_length * height);
    if stride == row_length {
        // SAFETY: The rows are contiguous, so the whole image is `row_length * height` bytes.
        pixels.extend_from_slice(unsafe { slice::from_raw_parts(bgra, row_length * height) });
    } else {
        for row in 0..height {
            // SAFETY: Each row starts `stride` bytes after the last and holds `row_length` bytes.
            pixels.extend_from_slice(unsafe {
                slice::from_raw_parts(bgra.add(row * stride), row_length)
            });
        }
    }
    if opaque {
        // SAFETY: Any four bytes are a valid u32.
        let (head, words, tail) = unsafe { pixels.align_to_mut::<u32>() };
        debug_assert!(
            head.is_empty() && tail.is_empty(),
            "a Vec<u8> of pixels is aligned for u32"
        );
        for word in words {
            *word |= u32::from_le_bytes([0, 0, 0, 0xff]);
        }
    }
    pixels
}

unsafe extern "C" fn on_ready(
    context: *mut c_void,
    ok: bool,
    error: *const c_char,
    error_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, error) = unsafe { (shared(context), string(error, error_length)) };
    let result = if ok {
        Ok(())
    } else {
        Err(error.unwrap_or_else(|| "unknown error".into()))
    };
    shared.send(EngineEvent::Ready(result));
}

unsafe extern "C" fn on_tab_opened(
    context: *mut c_void,
    tab: TabId,
    opener: TabId,
    activate: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabOpened {
        tab,
        opener: (opener != 0).then_some(opener),
        activate,
    });
}

unsafe extern "C" fn on_tab_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.frames.lock().remove(&tab);
    shared.send(EngineEvent::TabClosed(tab));
}

unsafe extern "C" fn on_title_changed(
    context: *mut c_void,
    tab: TabId,
    title: *const c_char,
    title_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, title) = unsafe { (shared(context), string(title, title_length)) };
    shared.send(EngineEvent::TitleChanged(tab, title.unwrap_or_default()));
}

unsafe extern "C" fn on_url_changed(
    context: *mut c_void,
    tab: TabId,
    url: *const c_char,
    url_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, url) = unsafe { (shared(context), string(url, url_length)) };
    shared.send(EngineEvent::UrlChanged(tab, url.unwrap_or_default()));
}

unsafe extern "C" fn on_loading_changed(context: *mut c_void, tab: TabId, is_loading: bool) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::LoadingChanged(tab, is_loading));
}

unsafe extern "C" fn on_navigation_changed(
    context: *mut c_void,
    tab: TabId,
    can_go_back: bool,
    can_go_forward: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::NavigationChanged {
        tab,
        can_go_back,
        can_go_forward,
    });
}

#[allow(clippy::too_many_arguments, reason = "the signature of the C callback")]
unsafe extern "C" fn on_frame(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
    device_pixel_ratio: f64,
) {
    if width == 0 || height == 0 || bgra.is_null() {
        return;
    }
    // SAFETY: The engine calls back with its context, and a frame of `height` rows `stride` bytes apart.
    let (shared, bgra) = unsafe {
        (
            shared(context),
            copy_pixels(width, height, stride, bgra, opaque),
        )
    };
    let frame = Frame {
        width,
        height,
        device_pixel_ratio: device_pixel_ratio as f32,
        bgra,
    };
    // Only an empty slot needs a wakeup. A full one was already announced, and the shell has yet to take it.
    if shared.frames.lock().insert(tab, frame).is_none() {
        shared.send(EngineEvent::FrameReady(tab));
    }
}

unsafe extern "C" fn on_favicon_changed(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let favicon = (width > 0 && height > 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.0,
        // SAFETY: The engine passes an image of `height` rows `stride` bytes apart.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, false) },
    });
    shared.send(EngineEvent::FaviconChanged(tab, favicon));
}

unsafe extern "C" fn on_cursor_changed(context: *mut c_void, tab: TabId, cursor: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let cursor = match cursor {
        sys::ZB_CURSOR_HAND => CursorStyle::PointingHand,
        sys::ZB_CURSOR_IBEAM => CursorStyle::IBeam,
        sys::ZB_CURSOR_CROSSHAIR => CursorStyle::Crosshair,
        sys::ZB_CURSOR_RESIZE_HORIZONTAL => CursorStyle::ResizeLeftRight,
        sys::ZB_CURSOR_RESIZE_VERTICAL => CursorStyle::ResizeUpDown,
        sys::ZB_CURSOR_RESIZE_DIAGONAL_TLBR => CursorStyle::ResizeUpLeftDownRight,
        sys::ZB_CURSOR_RESIZE_DIAGONAL_BLTR => CursorStyle::ResizeUpRightDownLeft,
        sys::ZB_CURSOR_RESIZE_COLUMN => CursorStyle::ResizeColumn,
        sys::ZB_CURSOR_RESIZE_ROW => CursorStyle::ResizeRow,
        sys::ZB_CURSOR_OPEN_HAND => CursorStyle::OpenHand,
        sys::ZB_CURSOR_CLOSED_HAND => CursorStyle::ClosedHand,
        sys::ZB_CURSOR_NOT_ALLOWED => CursorStyle::OperationNotAllowed,
        // FIXME: Hide the cursor over the page.
        _ => CursorStyle::Arrow,
    };
    shared.send(EngineEvent::CursorChanged(tab, cursor));
}

unsafe extern "C" fn on_link_hovered(
    context: *mut c_void,
    tab: TabId,
    url: *const c_char,
    url_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, url) = unsafe { (shared(context), string(url, url_length)) };
    shared.send(EngineEvent::LinkHovered(tab, url));
}

unsafe extern "C" fn on_remote_layer_changed(context: *mut c_void, context_id: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::RemoteLayerChanged(NonZeroU32::new(context_id)));
}
