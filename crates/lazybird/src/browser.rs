mod actions;
mod app_menu;
mod automation;
mod bookmarks_bar;
mod bookmarks_page;
mod cancel_drag;
mod context_menu;
mod crash_screen;
mod dialog_focus;
mod downloads_panel;
mod engine_events;
mod extension_menus;
mod extensions;
mod file_drop;
mod find_bar;
mod history_menu;
mod hovered_link;
mod location_bar;
mod look_up;
mod media_keys;
mod new_tab_page;
mod page_area;
mod page_bubbles;
mod page_popups;
mod pointer_lock;
mod prompts;
mod reader_view;
mod screenshot;
mod sidebar;
mod site_settings;
mod swipe;
mod sync_dialog;
mod tab_view;
mod tabs;
mod text_input;
mod theme_browser;
mod theme_picker;
mod theming;
mod toolbar;
mod welcome;
mod window_controls;
mod windows;

pub use automation::Automation;
pub(crate) use extensions::is_firefox_add_on_file;
pub use extensions::windows::{
    apply_requested_bounds, do_window_request, reopen_closed_session_for_extension,
    set_window_state,
};
#[cfg(target_os = "macos")]
pub use media_keys::macos::listen as listen_for_media_keys;
pub(crate) use new_tab_page::NEW_TAB_PAGE_URL;
pub use tabs::closing::Leaving;
pub use windows::{Privacy, WindowContents};

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    num::NonZeroU32,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use futures::channel::oneshot;
use gpui::{
    AnyElement, Bounds, Context, Entity, FocusHandle, ImageFrame, Pixels, RenderImage,
    SharedString, Subscription, Task, Window, WindowBackgroundAppearance, actions, div, prelude::*,
    px,
};
use gpui_component::input::InputState;

use crate::{
    bookmarks::Bookmarks,
    engine::{
        AppearanceSettings, DeviceSize, EditCommand, Engine, Frame, KeyEventKind,
        LocationBarDestination, PageAddress, PageCrash, PageCursor, ShowBookmarksBar, TabId,
        TabSettings, WindowDisplay, WindowId, system_accent_color,
    },
    extension_colors::{BarThemes, ExtensionColors},
    hub::Hub,
    page::{PageFrame, PageState, modifier_bits},
    page_accessibility::{PageAccessibility, pages_are_read},
    page_view::PageView,
    tab_groups::{GroupId, TabGroup},
    theme::{Theme, ThemeRegistry},
    ui_state::UiState,
};
pub(crate) use location_bar::DeleteSuggestion;
use location_bar::{BookmarkState, LocationBar, LocationBarEvent, ReaderView};
use page_popups::{Entry, PagePopupKind, Placement, chosen_for_new_tab};
use tabs::on_browser;
use toolbar::toolbar_button;

actions!(
    lazybird,
    [
        NewTab,
        NewWindow,
        NewPrivateWindow,
        CloseTab,
        FocusLocation,
        Reload,
        ReloadWithoutCache,
        Stop,
        GoBack,
        GoForward,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        NextTab,
        PreviousTab,
        ToggleSidebar,
        ToggleTabView,
        ToggleBookmark,
        ToggleBookmarksBar,
        ShowBookmarks,
        Cut,
        Copy,
        Paste,
        SelectAll,
        Undo,
        Redo,
        OpenLadybirdWebsite,
        CopySystemInfo,
        ReportIssue,
        Minimize,
        ToggleFullScreen,
        AlwaysShowBookmarksBar,
        ShowBookmarksBarOnNewTabPage,
        ShowBookmarksBarOnHover,
        NeverShowBookmarksBar,
        SelectTheme,
        BrowseThemes,
        ShowSync,
        OpenSettings,
        ShowHistory,
        ShowExtensions,
        FindInPage,
        FindNext,
        FindPrevious,
        ShowDownloads,
        TakeScreenshot,
        ToggleSplitView,
        ToggleReaderView,
        ReopenClosedTab,
        SelectTab1,
        SelectTab2,
        SelectTab3,
        SelectTab4,
        SelectTab5,
        SelectTab6,
        SelectTab7,
        SelectTab8,
        SelectLastTab,
        ViewSource,
        OpenDevTools,
        CloseDevTools,
    ]
);

const PICTURE_IN_PICTURE_BUTTON: &str =
    include_str!("browser/scripts/picture_in_picture_button.js");
const DEFAULT_SIDEBAR_WIDTH: f32 = 240.;
const MIN_SIDEBAR_WIDTH: f32 = 160.;
const MAX_SIDEBAR_WIDTH: f32 = 480.;
const TOOLBAR_HEIGHT: f32 = 44.;
/// The smallest gap on each side of the location bar. The user drags these gaps to move the window.
const TOOLBAR_DRAG_GAP: f32 = 28.;
const MAX_LOCATION_BAR_WIDTH: f32 = 1400.;
/// The room at the left end of the window's top row for the buttons of macOS. Windows has its buttons at the right end.
const TRAFFIC_LIGHTS_WIDTH: f32 = if cfg!(windows) { 8. } else { 78. };
/// Tabs start at this size until the page area is laid out for the first time.
const DEFAULT_PAGE_SIZE: DeviceSize = DeviceSize {
    width: 1200,
    height: 800,
};

struct Tab {
    id: TabId,
    title: SharedString,
    url: SharedString,
    /// Empty until the engine reports it: a restored tab shows its URL.
    address: PageAddress,
    is_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    /// Only the active tab keeps its newest frame.
    frame: Option<(Arc<RenderImage>, f32)>,
    favicon: Option<Arc<RenderImage>>,
    preview: Option<Arc<RenderImage>>,
    cursor: PageCursor,
    /// The page's canvas color, once the engine reports it.
    page_background: Option<gpui::Hsla>,
    hovered_link: Option<SharedString>,
    /// Why the tab has no page to show.
    crash: Option<PageCrash>,
    group: Option<GroupId>,
    /// Pinned tabs come first in the list and are in no group. A pinned tab closes only after the user unpins it.
    pinned: bool,
    /// The dialog shows only while the tab shows.
    dialog: Option<prompts::dialogs::PageDialog>,
    /// A request to sign in, which waits for `dialog` to close.
    waiting_authentication: Option<crate::engine::AuthenticationRequest>,
    /// The engine has no page for the tab: the tab comes from a restored session, or the engine discarded its page to
    /// free memory. The engine opens the page when the tab shows.
    unloaded: bool,
    /// Oldest first. Only the first prompt shows, and only while the tab shows.
    permission_prompts: Vec<prompts::permissions::PendingPermission>,
    input_method: crate::engine::InputMethodState,
    /// A factor of the page's normal size.
    zoom: f64,
    indicators: crate::engine::TabIndicators,
    /// What the page captures, while `indicators` shows that it shares a display.
    shared_displays: Vec<crate::engine::SharedDisplay>,
    /// The muted state that the tab shows. It changes as soon as the user mutes the tab.
    muted: bool,
    /// The muted state that the engine reported last.
    engine_muted: bool,
    /// The current step of the page's WebAuthn ceremony, for example a sign-in with a passkey. It shows only while the
    /// tab shows.
    passkey: Option<prompts::passkeys::PasskeyState>,
    /// The engine keeps the tab's history in the profile under this key. A tab of a private window has none.
    history_key: Option<u64>,
    reader_view: ReaderView,
    /// The last script of reader view. Only the result of this script counts.
    reader_view_request: Option<u64>,
    /// The page's accessibility tree, which the browser asks for only while an assistive technology reads the window.
    accessibility: Option<Rc<RefCell<PageAccessibility>>>,
    /// The tab that an extension chose to become active when this one closes while it is active.
    successor: Option<TabId>,
}

#[derive(Clone, Copy, Default)]
enum TabPlacement {
    #[default]
    End,
    Start,
    After(TabId),
}

#[derive(Clone, Copy, Default)]
struct OpenTab {
    destination_kind: LocationBarDestination,
    placement: TabPlacement,
    pinned: bool,
    /// The new tab opens behind the active tab and does not become active.
    background: bool,
    /// The new tab reopens this closed tab, with its history.
    closed_tab: Option<TabId>,
    /// The new tab starts as a copy of this tab, with its history.
    copied_tab: Option<TabId>,
    /// The key of the tab's kept history, for a tab that opens again.
    history_key: Option<u64>,
    /// The new tab goes at the end of this group.
    group: Option<GroupId>,
}

fn site_of(url: &str) -> &str {
    match url.split_once("://") {
        Some((_, rest)) => rest.split(['/', '?', '#']).next().unwrap_or_default(),
        None => url,
    }
}

impl Tab {
    /// The host of the page, or the whole URL when it has none, as in `about:settings`.
    fn site(&self) -> &str {
        site_of(&self.url)
    }

    fn page_frame(&self) -> Option<PageFrame> {
        let (image, scale_factor) = self.frame.as_ref()?;
        Some(PageFrame {
            image: image.clone(),
            scale_factor: *scale_factor,
        })
    }

    fn new(id: TabId) -> Self {
        Self {
            id,
            title: "New Tab".into(),
            url: SharedString::default(),
            address: PageAddress::default(),
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
            frame: None,
            favicon: None,
            preview: None,
            cursor: PageCursor::default(),
            page_background: None,
            hovered_link: None,
            crash: None,
            group: None,
            pinned: false,
            dialog: None,
            waiting_authentication: None,
            unloaded: false,
            permission_prompts: Vec::new(),
            input_method: Default::default(),
            zoom: 1.,
            indicators: Default::default(),
            shared_displays: Vec::new(),
            muted: false,
            engine_muted: false,
            passkey: None,
            history_key: None,
            reader_view: ReaderView::Unavailable,
            reader_view_request: None,
            accessibility: None,
            successor: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabLayout {
    Horizontal,
    /// In a sidebar, under the toolbar.
    Vertical,
    /// In a sidebar. While the sidebar is open, it also holds the toolbar.
    Sidebar,
}

enum EngineState {
    Starting,
    Running,
    Failed(SharedString),
    Stopped,
}

pub struct Browser {
    window_id: WindowId,
    privacy: Privacy,
    /// The window opens these contents when the engine is ready.
    pending_contents: Option<WindowContents>,
    engine: Option<Engine>,
    engine_state: EngineState,
    tabs: Vec<Tab>,
    active_tab: Option<TabId>,
    /// The pages that wait for the user to choose files. When a page's sender drops, the files chosen for it go nowhere.
    file_pickers: HashMap<TabId, oneshot::Sender<()>>,
    close_queue: tabs::closing::CloseQueue,
    /// The groups are in no particular order. The tabs of a group are next to each other in `tabs`.
    groups: Vec<TabGroup>,
    next_group_id: u64,
    group_editor: Option<GroupEditor>,
    sidebar: sidebar::Sidebar,
    /// Every window shares the bookmarks.
    bookmarks: Rc<RefCell<Bookmarks>>,
    bookmarks_bar: bookmarks_bar::BookmarksBar,
    /// The first settings say whether the bar shows when the window opens. Only later changes slide the bar.
    has_appearance_settings: bool,
    location_bar: Entity<LocationBar>,
    theme: Theme,
    /// The themes of the bars around the page, which an extension can color.
    bars: BarThemes,
    extension_colors: ExtensionColors,
    themes: Rc<ThemeRegistry>,
    theme_picker: Option<theme_picker::ThemePicker>,
    new_tab_page: new_tab_page::NewTabPage,
    extension_prompt: Option<extensions::ExtensionPromptState>,
    appearance_settings: AppearanceSettings,
    /// The settings also keep the sidebar's width and whether the sidebar is open.
    tab_settings: TabSettings,
    always_on_top: bool,
    /// Always so on Windows. A test sets it to see the window as on Windows.
    draws_window_controls: bool,
    system_accent: gpui::Hsla,
    /// The settings that the welcome screen shows, while it shows.
    welcome: Option<crate::engine::WelcomeSettings>,
    /// The welcome screen has the keyboard while it shows, so keys reach neither the location bar nor the page.
    welcome_focus: FocusHandle,
    welcome_scroll: gpui::ScrollHandle,
    page_view: Option<PageView>,
    /// The CoreAnimation context that the page view shows. With `None`, the page area paints copies of the frames.
    remote_layer: Option<NonZeroU32>,
    /// This handle has focus while keys go to the page. When there is a page view, the handle belongs to the page view.
    page_focus: FocusHandle,
    /// The automation channel reads the pages' accessibility trees, as an assistive technology does.
    automation_reads_accessibility: bool,
    /// [`pages_are_read`], except in tests.
    pages_are_read: fn() -> bool,
    /// A context menu or the options of a `<select>` element.
    page_popup: Option<page_popups::PagePopup>,
    history_request: Option<history_menu::HistoryRequest>,
    site_settings: Option<site_settings::SiteSettingsPanel>,
    screenshot: Option<screenshot::Screenshot>,
    /// The value that the window got last. The new tab page shows the window's blur through the page.
    background_appearance: WindowBackgroundAppearance,
    sync_dialog: Option<sync_dialog::SyncDialog>,
    notice: Option<page_popups::Notice>,
    tooltip: Option<page_bubbles::PageBubble>,
    validation_message: Option<page_bubbles::PageBubble>,
    /// The last definition that the window showed. AppKit draws the popover, so tests and the automation channel read
    /// this.
    shown_definition: Option<look_up::ShownDefinition>,
    pointer_lock: Option<pointer_lock::PointerLock>,
    paste_prompt: Option<page_bubbles::PastePrompt>,
    swipe: Option<swipe::Swipe>,
    find_bar: Option<find_bar::FindBar>,
    split: Option<tabs::split::Split>,
    /// The splits whose tabs don't show. Showing either tab of one shows the split again.
    hidden_splits: Vec<tabs::split::Split>,
    split_pane: Option<tabs::split::SplitPane>,
    hovered_tab: Option<tabs::previews::HoveredTab>,
    /// The tab under the pointer, and the place next to it where the dragged tab would go.
    tab_drop_hint: Option<(TabId, sidebar::DropPlace)>,
    tab_drag: tabs::drag::TabDrag,
    extension_buttons: extensions::buttons::ExtensionButtons,
    extension_sidebars: extensions::sidebar::ExtensionSidebars,
    app_menu: app_menu::AppMenu,
    /// The latest is last. A split shows the latest beside the active tab.
    previous_active_tabs: Vec<TabId>,
    /// What extensions last heard of this window.
    window_report: Option<crate::engine::WindowReport>,
    /// The tab that the user moved since the last report.
    moved_tab: Option<TabId>,
    /// What an extension put before the page's title in the window's title.
    title_preface: String,
    /// The extension's request that opened the window. The window answers it with its first report.
    open_request: Option<crate::hub::OpenedWindowAnswer>,
    /// The closed window that this window takes the place of, until its first report.
    reopened_window: Option<WindowId>,
    /// `window.close()` closes the tabs that the window opens with.
    scripts_may_close_first_tabs: bool,
    /// The extensions' requests to close the window. The window answers them as it closes.
    close_requests: Vec<u64>,
    tab_view: Option<tab_view::TabView>,
    /// The bounds of the tab view's button at the last paint.
    tab_view_button: Rc<Cell<Bounds<Pixels>>>,
    /// The IDs of the machines whose tabs the tab view hides.
    folded_machines: HashSet<String>,
    downloads: Entity<crate::downloads::Downloads>,
    downloads_panel: Option<downloads_panel::DownloadsPanel>,
    /// The bounds of the downloads button at the last paint. The downloads panel hangs from these bounds.
    downloads_button: Rc<Cell<Bounds<Pixels>>>,
    /// The find bar starts with this query when it opens again.
    last_find_query: Option<String>,
    marked_text: Option<(TabId, String)>,
    /// The engine sends the result of a script back with the script's number.
    next_script_request: u64,
    page_state: Rc<RefCell<PageState>>,
    /// The tab whose page files from outside the browser are dragged over.
    file_drag_tab: Option<TabId>,
    resize_sync: Rc<crate::resize_sync::ResizeSync>,
    /// The display that the engine was last told the window is on.
    display: Option<WindowDisplay>,
    /// Every window shares this state.
    ui_state: Rc<RefCell<UiState>>,
    save_ui_state: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

struct GroupEditor {
    group: GroupId,
    /// The top left corner, in window coordinates.
    position: gpui::Point<gpui::Pixels>,
    name_field: Entity<InputState>,
    _subscription: Subscription,
}

impl Browser {
    pub fn new(
        window_id: WindowId,
        contents: WindowContents,
        privacy: Privacy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let location_bar = cx.new(|cx| LocationBar::new(privacy, window, cx));

        let hub = Hub::global(cx);
        let engine = hub.engine();
        let engine_state = match hub.engine_failure() {
            Some(failure) => EngineState::Failed(failure),
            None if hub.is_running() => EngineState::Running,
            None => EngineState::Starting,
        };
        let downloads = hub.downloads();
        let bookmarks = hub.bookmarks();
        let ui_state = hub.ui_state();
        let themes = hub.themes();
        let engine_is_running = hub.is_running();
        if let Some(engine) = &engine {
            engine.open_window(window_id, privacy.is_private());
        }
        if let Some(handle) = window.window_handle().downcast::<Self>() {
            Hub::register_window(window_id, handle, cx);
        }
        // A window that opens after the engine started did not get the settings that the engine sent at the start. So
        // call `engine_started` now.
        if engine_is_running {
            cx.defer_in(window, |this, window, cx| this.engine_started(window, cx));
        }

        // A test has no Compositor to show pages. A test also must not make AppKit views, because it does not run on
        // the main thread. So a test's pages show copies of their frames, as they do where there is no native view.
        let page_view = engine
            .clone()
            .filter(|_| !cx.is_test() && crate::page_view::AVAILABLE)
            .and_then(|engine| {
                PageView::new(engine, window, cx)
                    .inspect_err(|error| log::error!("Unable to create the page view: {error:#}"))
                    .ok()
            });
        let page_focus = match &page_view {
            Some(page_view) => page_view.focus_handle(cx),
            None => cx.focus_handle(),
        };

        let mut subscriptions = vec![
            cx.subscribe_in(&location_bar, window, Self::handle_location_bar_event),
            Self::cancel_drag_on_escape(window, cx),
            cx.on_focus(&page_focus, window, |this, window, cx| {
                // The page focus belongs to the left pane of a split. So a click into the left pane makes the left tab
                // active.
                if let Some(split) = &this.split
                    && this.active_tab == Some(split.right)
                {
                    let left = split.left;
                    this.activate_tab(left, window, cx);
                }
                if let (Some(engine), Some(tab)) = (&this.engine, this.active_tab) {
                    engine.set_tab_focused(tab, true);
                }
            }),
            cx.on_blur(&page_focus, window, |this, _, _| {
                // A menu that the page opened takes the keyboard for the page. If the page loses the focus, the page
                // closes the menu. So do not tell the engine.
                if this.page_popup_is_open() {
                    return;
                }
                if let (Some(engine), Some(tab)) = (&this.engine, this.active_tab) {
                    engine.set_tab_focused(tab, false);
                }
            }),
            // What had the keyboard is gone, such as a menu that the page closed. Without a focus, no shortcut works.
            cx.on_focus_lost(window, |this, window, cx| {
                // The site settings panel takes the focus before it shows, and must keep it.
                if window.focused(cx).is_some() {
                    return;
                }
                match this.tab_view_focus(cx) {
                    Some(focus) => window.focus(&focus, cx),
                    None => this.focus_page(window, cx),
                }
            }),
            cx.observe_window_appearance(window, |this, window, cx| {
                this.appearance_changed(window, cx);
            }),
            // A window that moves to another display changes its bounds.
            cx.observe_window_bounds(window, |this, window, cx| {
                this.send_display(window, cx);
                this.report_window(window, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.report_window(window, cx);
                if window.is_window_active() {
                    // GPUI tells of a new accent color on Windows only when the appearance changes too.
                    if cfg!(windows) && this.system_accent != system_accent_color() {
                        this.appearance_changed(window, cx);
                    }
                    Hub::window_activated(this.window_id, cx);
                    // gpui-component's theme is global. The menus and fields take their colors from the active window,
                    // and that window can be private.
                    this.theme.apply_to_components(cx);
                    cx.refresh_windows();
                }
            }),
        ];
        cx.on_release(|this, cx| this.released(cx)).detach();
        let browser = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let browser = browser.clone();
            // The window system waits for this answer, so the window closes itself after its pages agreed.
            window
                .spawn(cx, async move |cx| {
                    browser
                        .update_in(cx, |this, window, cx| {
                            this.ask_to_leave(Leaving::CloseWindow, window, cx)
                        })
                        .ok();
                })
                .detach();
            false
        });
        let theme = Theme::default();
        subscriptions.push(cx.observe(&downloads, |_, _, cx| cx.notify()));
        let extension_keywords = Hub::global(cx).extension_keywords();
        location_bar.update(cx, |location_bar, cx| {
            location_bar.set_engine(engine.clone());
            location_bar.set_extension_keywords(&extension_keywords, window, cx);
        });
        let sidebar_collapsed = ui_state.borrow().sidebar_collapsed;
        let saved_sidebar_width = ui_state.borrow().sidebar_width;

        let mut this = Self {
            window_id,
            privacy,
            pending_contents: Some(contents),
            engine,
            engine_state,
            tabs: Vec::new(),
            active_tab: None,
            file_pickers: HashMap::new(),
            close_queue: Default::default(),
            groups: Vec::new(),
            next_group_id: 1,
            group_editor: None,
            sidebar: sidebar::Sidebar::new(!sidebar_collapsed, saved_sidebar_width),
            bookmarks,
            bookmarks_bar: Default::default(),
            has_appearance_settings: false,
            location_bar,
            theme,
            bars: theme.into(),
            extension_colors: ExtensionColors::default(),
            themes,
            theme_picker: None,
            new_tab_page: Default::default(),
            extension_prompt: None,
            appearance_settings: AppearanceSettings::default(),
            // The tabs stay where they were last time until the engine sends the settings.
            tab_settings: TabSettings {
                vertical_tabs: true,
                vertical_tabs_expanded: !sidebar_collapsed,
                vertical_tabs_expand_on_hover: true,
                vertical_tabs_width: saved_sidebar_width.map(|width| width as u32),
                ..Default::default()
            },
            always_on_top: false,
            draws_window_controls: cfg!(windows),
            system_accent: system_accent_color(),
            welcome: None,
            welcome_focus: cx.focus_handle(),
            welcome_scroll: gpui::ScrollHandle::new(),
            page_view,
            remote_layer: None,
            page_focus,
            automation_reads_accessibility: false,
            pages_are_read,
            page_popup: None,
            history_request: None,
            site_settings: None,
            screenshot: None,
            background_appearance: WindowBackgroundAppearance::Opaque,
            sync_dialog: None,
            notice: None,
            tooltip: None,
            validation_message: None,
            shown_definition: None,
            pointer_lock: None,
            paste_prompt: None,
            swipe: None,
            find_bar: None,
            split: None,
            hidden_splits: Vec::new(),
            split_pane: None,
            hovered_tab: None,
            tab_drop_hint: None,
            extension_buttons: Default::default(),
            extension_sidebars: Default::default(),
            app_menu: Default::default(),
            previous_active_tabs: Vec::new(),
            window_report: None,
            moved_tab: None,
            title_preface: String::new(),
            open_request: None,
            reopened_window: None,
            scripts_may_close_first_tabs: false,
            close_requests: Vec::new(),
            tab_view: None,
            tab_view_button: Rc::default(),
            folded_machines: HashSet::new(),
            downloads,
            downloads_panel: None,
            downloads_button: Rc::default(),
            last_find_query: None,
            marked_text: None,
            next_script_request: 0,
            page_state: Rc::default(),
            file_drag_tab: None,
            tab_drag: tabs::drag::TabDrag::default(),
            resize_sync: crate::resize_sync::ResizeSync::new(window_id),
            display: None,
            ui_state,
            save_ui_state: None,
            _subscriptions: subscriptions,
        };
        this.update_theme(window, cx);
        this.send_display(window, cx);
        // Each change to the browser can change what extensions see of the window, and can move a split's tabs apart.
        cx.defer_in(window, |this, window, cx| {
            let browser = cx.entity();
            this._subscriptions
                .push(cx.observe_in(&browser, window, |this, _, window, cx| {
                    this.end_splits_moved_apart(window, cx);
                    this.report_window(window, cx)
                }));
        });
        this
    }

    fn send_display(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(engine) = &self.engine else {
            return;
        };
        let Some(display) = window_display(window, cx) else {
            return;
        };
        if self.display.replace(display) != Some(display) {
            log::debug!("Window {} is on {display:?}", self.window_id);
            engine.set_window_display(self.window_id, display);
        }
    }

    pub(super) fn display(&self) -> Option<WindowDisplay> {
        self.display
    }

    pub(super) fn sync_location_bar(&mut self, cx: &mut Context<Self>) {
        let state = BookmarkState {
            can_bookmark: self.active_tab().is_some_and(|tab| can_bookmark(&tab.url)),
            is_bookmarked: self.active_tab_is_bookmarked(),
        };
        let reader_view = self.active_reader_view();
        let zoom = self.active_tab().map_or(1., |tab| tab.zoom);
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_bookmark_state(state, cx);
            location_bar.set_reader_view(reader_view, cx);
            location_bar.set_zoom(zoom, cx);
        });
    }

    fn show_location_bar_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_selection = !self.location_bar.read(cx).selected_text(cx).is_empty();
        let can_paste = copied_text(cx).is_some();
        let browser = cx.entity().downgrade();
        let edit = |label: &'static str, command: EditCommand| {
            Entry::item(
                label,
                on_browser(&browser, move |this, window, cx| {
                    this.edit(command, window, cx)
                }),
            )
        };
        let entries = vec![
            edit("Cut", EditCommand::Cut).enabled(has_selection),
            edit("Copy", EditCommand::Copy).enabled(has_selection),
            edit("Paste", EditCommand::Paste).enabled(can_paste),
            Entry::item(
                "Paste and Go",
                on_browser(&browser, |this, window, cx| {
                    let Some(text) = copied_text(cx) else {
                        return;
                    };
                    let in_new_tab = chosen_for_new_tab(window, cx);
                    this.location_bar.update(cx, |location_bar, cx| {
                        location_bar.go_to_copied(&text, in_new_tab, cx)
                    })
                }),
            )
            .enabled(can_paste),
            Entry::Separator,
            edit("Select All", EditCommand::SelectAll),
        ];
        // The field keeps the keyboard. Without it, the field would give up the text that the user typed.
        let takes_focus = false;
        self.show_page_popup(
            PagePopupKind::ContextMenu,
            entries,
            window.mouse_position(),
            Placement::Pointer,
            takes_focus,
            window,
            cx,
        );
    }

    fn handle_location_bar_event(
        &mut self,
        _: &Entity<LocationBar>,
        event: &LocationBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            LocationBarEvent::Submit {
                text,
                destination_kind,
                used,
                in_new_tab,
            } => {
                // A private window leaves nothing behind, so the engine does not learn from it.
                if let (Some(engine), Some(used), false) =
                    (&self.engine, used, self.privacy.is_private())
                {
                    engine.record_location_bar_use(used.clone());
                }
                match (&self.engine, self.active_tab) {
                    (Some(engine), Some(tab)) if !in_new_tab => {
                        engine.load_from_location_bar(tab, text, *destination_kind)
                    }
                    _ => {
                        let options = OpenTab {
                            destination_kind: *destination_kind,
                            ..OpenTab::default()
                        };
                        self.open_tab_with(text, options, window, cx);
                    }
                }
                self.focus_page(window, cx);
            }
            LocationBarEvent::Cancel => {
                // The field keeps the keyboard while its menu is open, so Escape comes here.
                self.close_page_popup(cx);
                self.focus_page(window, cx)
            }
            LocationBarEvent::ToggleBookmark => self.toggle_bookmark(&ToggleBookmark, window, cx),
            LocationBarEvent::ToggleReaderView => {
                self.toggle_reader_view(&ToggleReaderView, window, cx)
            }
            LocationBarEvent::ShowSiteSettings => self.toggle_site_settings(window, cx),
            LocationBarEvent::ResetZoom => self.reset_zoom(&ResetZoom, window, cx),
            LocationBarEvent::PageDragged => self.page_drag_started(),
            LocationBarEvent::ShowMenu => self.show_location_bar_menu(window, cx),
        }
    }

    fn tab_layout(&self) -> TabLayout {
        match (
            self.tab_settings.vertical_tabs,
            self.tab_settings.everything_in_sidebar,
        ) {
            (false, _) => TabLayout::Horizontal,
            (true, false) => TabLayout::Vertical,
            (true, true) => TabLayout::Sidebar,
        }
    }

    /// When this is true, the window has no toolbar row.
    fn toolbar_in_sidebar(&self) -> bool {
        self.tab_layout() == TabLayout::Sidebar && self.sidebar.expanded
    }

    /// A sidebar that holds the toolbar is always on the left.
    fn sidebar_on_right(&self) -> bool {
        self.tab_layout() == TabLayout::Vertical && self.tab_settings.vertical_tabs_on_right
    }

    fn tab_settings_changed(&mut self, settings: TabSettings, cx: &mut Context<Self>) {
        self.tab_settings = settings;
        if settings.vertical_tabs_expanded != self.sidebar.expanded {
            self.sidebar.expanded = settings.vertical_tabs_expanded;
            self.sidebar.toggles += 1;
            self.sidebar.peek = false;
        }
        self.sidebar.width = settings
            .vertical_tabs_width
            .map_or(DEFAULT_SIDEBAR_WIDTH, |width| width as f32)
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        cx.notify();
    }

    fn shows_remote_layer(&self) -> bool {
        self.remote_layer.is_some()
    }

    fn drop_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let frames: Vec<_> = self
            .tabs
            .iter_mut()
            .filter_map(|tab| tab.frame.take())
            .collect();
        for (image, _) in frames {
            cx.drop_image(image, Some(window));
        }
    }

    /// When the page shows a dialog, the dialog gets the keyboard.
    pub(super) fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab_view(cx);
        if self.shows_welcome() {
            window.focus(&self.welcome_focus, cx);
        } else if !self.focus_page_dialog(window, cx) {
            let focus = self.active_pane_focus();
            window.focus(&focus, cx);
        }
    }

    /// The new tab page is for typing a location, so it gives the location bar the keyboard each time it shows.
    pub(super) fn focus_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab_is_new_tab_page() {
            self.focus_location_bar(window, cx);
        } else {
            self.focus_page(window, cx);
        }
    }

    fn focus_location_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab_view(cx);
        if self.shows_welcome() {
            window.focus(&self.welcome_focus, cx);
            return;
        }
        self.location_bar
            .update(cx, |location_bar, cx| location_bar.focus(window, cx));
    }

    fn with_active_tab(&self, action: impl FnOnce(&Engine, TabId)) {
        if let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) {
            action(engine, tab);
        }
    }

    fn edit(&mut self, command: EditCommand, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_focus.is_focused(window) {
            match command {
                // Editors such as Slate in Discord keep their own undo history and undo on the key, which the shortcut's
                // binding would otherwise keep from the page. The engine undoes on the key itself when the page lets it.
                EditCommand::Undo | EditCommand::Redo => {
                    let mut modifiers = gpui::Modifiers::secondary_key(cx);
                    modifiers.shift = command == EditCommand::Redo;
                    let modifiers = modifier_bits(&modifiers);
                    self.with_active_tab(|engine, tab| {
                        for kind in [KeyEventKind::Down, KeyEventKind::Up] {
                            engine.key_event(tab, kind, "z", None, modifiers, false);
                        }
                    });
                }
                _ => self.with_active_tab(|engine, tab| engine.edit(tab, command)),
            }
            return;
        }
        // gpui-component's `has_focused_input` needs gpui-component's `Root` view. This window does not use `Root`.
        location_bar::edit_focused_input(command, window, cx);
    }

    /// Saves only after the state stops changing for a moment. For example, the state changes all the time while the
    /// user drags the sidebar's edge.
    pub(super) fn save_ui_state(&mut self, cx: &mut Context<Self>) {
        let state = {
            let mut ui_state = self.ui_state.borrow_mut();
            ui_state.sidebar_width = Some(self.sidebar.width);
            ui_state.sidebar_collapsed = !self.sidebar.expanded;
            if let Some(width) = self.extension_sidebars.width {
                ui_state.extension_sidebar_width = Some(width);
            }
            ui_state.clone()
        };
        self.save_ui_state = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            // The settings also keep the sidebar's state. The engine then sends the changed settings back.
            this.update(cx, |this, cx| {
                let settings = TabSettings {
                    vertical_tabs_expanded: this.sidebar.expanded,
                    vertical_tabs_width: Some(this.sidebar.width as u32),
                    ..this.tab_settings
                };
                if settings != this.tab_settings
                    && Hub::global(cx).tab_settings().is_some()
                    && let Some(engine) = &this.engine
                {
                    this.tab_settings = settings;
                    engine.set_tab_settings(settings);
                }
            })
            .ok();
            cx.background_spawn(async move { state.save() }).await;
        }));
    }

    fn update_menus(&self, cx: &mut Context<Self>) {
        let state = crate::menu_bar::MenuState {
            show_bookmarks_bar: self.appearance_settings.show_bookmarks_bar,
            devtools_running: Hub::global(cx).devtools_port().is_some(),
        };
        crate::menu_bar::set_menus(cx, &state);
    }
}

impl Browser {
    fn on_browser_actions(
        &self,
        element: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        element
            .on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(Self::new_window))
            .on_action(cx.listener(Self::new_private_window))
            .on_action(cx.listener(Self::reopen_closed_tab))
            .on_action(cx.listener(Self::close_active_tab))
            .on_action(cx.listener(Self::focus_location))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(Self::reload_without_cache))
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::reset_zoom))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_tab_view))
            .on_action(cx.listener(Self::toggle_bookmark))
            .on_action(cx.listener(Self::toggle_bookmarks_bar))
            .on_action(cx.listener(Self::show_bookmarks))
            .on_action(cx.listener(Self::toggle_reader_view))
            .on_action(cx.listener(Self::open_ladybird_website))
            .on_action(cx.listener(Self::copy_system_info))
            .on_action(cx.listener(Self::report_issue))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::view_source))
            .on_action(cx.listener(Self::open_devtools))
            .on_action(cx.listener(Self::close_devtools))
            .on_action(cx.listener(Self::show_history))
            .on_action(cx.listener(Self::show_extensions))
            .on_action(cx.listener(Self::show_sync))
            .on_action(
                cx.listener(|this, _: &FindInPage, window, cx| this.open_find_bar(window, cx)),
            )
            .on_action(cx.listener(Self::show_downloads))
            .on_action(cx.listener(|this, _: &TakeScreenshot, window, cx| {
                this.toggle_screenshot(window, cx)
            }))
            .on_action(cx.listener(Self::toggle_split_view))
            .on_action(cx.listener(|this, _: &SelectTab1, window, cx| {
                this.select_tab_at(Some(0), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab2, window, cx| {
                this.select_tab_at(Some(1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab3, window, cx| {
                this.select_tab_at(Some(2), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab4, window, cx| {
                this.select_tab_at(Some(3), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab5, window, cx| {
                this.select_tab_at(Some(4), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab6, window, cx| {
                this.select_tab_at(Some(5), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab7, window, cx| {
                this.select_tab_at(Some(6), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab8, window, cx| {
                this.select_tab_at(Some(7), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectLastTab, window, cx| {
                this.select_tab_at(None, window, cx)
            }))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(|this, _: &AlwaysShowBookmarksBar, _, _| {
                this.set_show_bookmarks_bar(ShowBookmarksBar::Always)
            }))
            .on_action(cx.listener(|this, _: &ShowBookmarksBarOnNewTabPage, _, _| {
                this.set_show_bookmarks_bar(ShowBookmarksBar::OnNewTabPage)
            }))
            .on_action(cx.listener(|this, _: &ShowBookmarksBarOnHover, _, _| {
                this.set_show_bookmarks_bar(ShowBookmarksBar::OnHover)
            }))
            .on_action(cx.listener(|this, _: &NeverShowBookmarksBar, _, _| {
                this.set_show_bookmarks_bar(ShowBookmarksBar::Never)
            }))
            .on_action(
                cx.listener(|this, _: &Cut, window, cx| this.edit(EditCommand::Cut, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Copy, window, cx| this.edit(EditCommand::Copy, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Paste, window, cx| {
                    this.edit(EditCommand::Paste, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                this.edit(EditCommand::SelectAll, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &Undo, window, cx| this.edit(EditCommand::Undo, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Redo, window, cx| this.edit(EditCommand::Redo, window, cx)),
            )
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        self.end_lost_pointer_lock(window, cx);
        self.request_accessibility_tree(window);
        self.fit_tab_view(window);

        let title = self
            .active_tab()
            .map(|tab| self.shown_tab_title(tab).to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Lazybird".into());
        let title = format!("{}{title}", self.title_preface);
        match self.privacy {
            Privacy::Normal => window.set_window_title(&title),
            Privacy::Private => window.set_window_title(&format!("{title} — Private Browsing")),
        }

        // The window draws the system's blur behind it only while the new tab page shows through. A window that is not
        // opaque costs more to draw.
        let frosted = self.shows_frosted_new_tab_page();
        let background_appearance = if frosted {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        };
        if background_appearance != self.background_appearance {
            self.background_appearance = background_appearance;
            window.set_background_appearance(background_appearance);
        }

        div()
            .id("browser")
            .key_context("Browser")
            .size_full()
            .flex()
            .flex_col()
            .when(!frosted, |this| this.bg(theme.chrome))
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .capture_key_down(cx.listener(Self::escape_pointer_lock))
            .capture_key_down(cx.listener(Self::media_key_down))
            .capture_any_mouse_up(cx.listener(|this, _, _, _| this.bookmark_drag_ended()))
            .map(|this| self.follow_tab_drags(this, cx))
            // The welcome screen keeps the user until they start browsing.
            .when(!self.shows_welcome(), |this| {
                self.on_browser_actions(this, cx)
            })
            .on_action(cx.listener(Self::toggle_theme_picker))
            .on_action(cx.listener(Self::browse_zed_themes))
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
            .when(self.tab_layout() == TabLayout::Horizontal, |this| {
                this.child(self.render_tab_strip(self.bars.tabs, window, cx))
            })
            .when(!self.toolbar_in_sidebar(), |this| {
                this.child(
                    div()
                        .id("top-bars")
                        .flex_none()
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            if *hovered
                                && !this.bookmarks_bar.hovered
                                && this.appearance_settings.show_bookmarks_bar
                                    == ShowBookmarksBar::OnHover
                            {
                                this.bookmarks_bar.hovered = true;
                                this.slide_bookmarks_bar(false, cx);
                                cx.notify();
                            }
                        }))
                        .child(self.render_toolbar(
                            self.bars.toolbar,
                            self.tab_layout() == TabLayout::Horizontal,
                            window,
                            cx,
                        )),
                )
            })
            .child({
                let has_sidebar = self.tab_layout() != TabLayout::Horizontal;
                let mut sidebar = has_sidebar.then(|| self.render_sidebar(self.bars.tabs, cx));
                let on_right = self.sidebar_on_right();
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .on_drag_move(cx.listener(
                        |this, event: &gpui::DragMoveEvent<sidebar::DraggedSidebarEdge>, _, cx| {
                            this.resize_sidebar(event, cx)
                        },
                    ))
                    // The floating bookmarks bar hides when the pointer leaves it for the sidebar.
                    .when(self.bookmarks_bar.hovered, |this| {
                        this.on_mouse_move(cx.listener(
                            |this, event: &gpui::MouseMoveEvent, _, cx| {
                                if !this.bookmarks_bar.bounds.get().contains(&event.position) {
                                    this.end_bookmarks_bar_hover(cx);
                                }
                            },
                        ))
                    })
                    .when(!on_right, |this| this.children(sidebar.take()))
                    .child(self.render_page_column(theme, window, cx))
                    .children(sidebar)
                    .when(has_sidebar, |this| {
                        this.children(self.render_sidebar_peek(self.bars.tabs, cx))
                    })
            })
            .children(self.render_tab_preview(theme))
            .children(self.render_extension_popup(theme, cx))
            .children(self.render_extension_popup_dialog(theme, cx))
            .children(self.render_permission_prompt(theme, window, cx))
            .children(self.render_passkey_prompt(theme, cx))
            .children(self.render_page_bubbles(theme, cx))
            .children(self.render_site_settings(theme, cx))
            .children(self.render_extensions_panel(theme, cx))
            .children(self.render_page_popup())
            .children(self.render_theme_picker(theme, window, cx))
            .children(self.render_bookmark_editor(theme, cx))
            .children(self.render_sync_dialog(theme, cx))
            .children(self.render_extension_prompt(theme, cx))
    }
}

/// The favicon of Ladybird's about:extensions page. So the toolbar button looks like the page that it opens. GPUI tints
/// this icon as it tints Lucide's icons.
pub(super) const EXTENSIONS_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 4.5h3a1.5 1.5 0 1 1 3 0h3v3a1.5 1.5 0 1 1 0 3v3h-9z"/></svg>"#;

fn move_window(event: &gpui::MouseDownEvent, window: &mut Window, _: &mut gpui::App) {
    if window.default_prevented() {
        return;
    }
    if event.click_count == 2 {
        // GPUI does nothing for a double click on Windows.
        if cfg!(windows) {
            window.zoom_window();
        } else {
            window.titlebar_double_click();
        }
    } else {
        window.start_window_move();
    }
}

fn copied_text(cx: &gpui::App) -> Option<String> {
    cx.read_clipboard(gpui::ClipboardKind::Standard)?
        .text()
        .filter(|text| !text.trim().is_empty())
}

fn window_display(window: &Window, cx: &gpui::App) -> Option<WindowDisplay> {
    let display = window.display(cx)?;
    let refresh_rate = display
        .refresh_interval()
        .map_or(60., |interval| 1. / interval.as_secs_f64());
    let screen = display.visible_bounds().size;
    Some(WindowDisplay {
        // Only on macOS is GPUI's display ID the one that the Compositor knows: the `CGDirectDisplayID`.
        id: cfg!(target_os = "macos").then(|| u64::from(display.id())),
        refresh_rate,
        screen_size: (screen.width.as_f32() as u32, screen.height.as_f32() as u32),
    })
}

fn window_is_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

fn can_bookmark(url: &str) -> bool {
    !url.is_empty() && url != "about:newtab" && url != "about:blank"
}

fn message(text: impl Into<SharedString>, theme: Theme) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .debug_selector({
            let text = text.clone();
            move || format!("message: {text}")
        })
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.sidebar)
        .text_color(theme.muted_text)
        .child(text)
        .into_any_element()
}

pub(crate) fn render_image(frame: Frame) -> Option<Arc<RenderImage>> {
    let Frame {
        width,
        height,
        device_pixel_ratio: _,
        bgra,
    } = frame;
    match ImageFrame::from_bgra(width, height, bgra, Duration::ZERO) {
        Ok(frame) => Some(Arc::new(RenderImage::from_frames([frame]))),
        Err(error) => {
            log::error!("Unable to show a frame of the page: {error:#}");
            None
        }
    }
}

#[cfg(test)]
mod ui_tests;
