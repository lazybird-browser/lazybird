mod actions;
mod app_menu;
mod automation;
mod bookmarks_bar;
mod context_menu;
mod downloads_panel;
mod engine_events;
mod extension_buttons;
mod extension_sidebar;
mod extension_windows;
mod extensions;
mod file_drop;
mod find_bar;
mod history_menu;
mod location_bar;
mod look_up;
mod new_tab_page;
mod page_area;
mod page_bubbles;
mod page_dialogs;
mod page_popups;
mod passkey_prompt;
mod permission_prompts;
mod pointer_lock;
mod reader_view;
mod screenshot;
mod sidebar;
mod sidebar_groups;
mod site_settings;
mod split;
mod swipe;
mod tab_drag;
mod tab_previews;
mod tab_strip;
mod tabs;
mod text_input;
mod theme_browser;
mod theme_picker;
mod theming;
mod toolbar;
mod welcome;
mod windows;

pub use automation::Automation;
pub use extension_windows::{apply_requested_bounds, do_window_request, set_window_state};
pub(crate) use new_tab_page::NEW_TAB_PAGE_URL;
pub use windows::{Privacy, WindowContents};

use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui::{
    AnyElement, Bounds, Context, Entity, FocusHandle, Focusable as _, ImageFrame, Pixels,
    RenderImage, SharedString, Subscription, Task, Window, WindowBackgroundAppearance, actions,
    div, prelude::*, px,
};
use gpui_component::input::InputState;

use crate::{
    bookmarks::Bookmarks,
    engine::{
        AppearanceSettings, DeviceSize, EditCommand, Engine, Frame, KeyEventKind, PageCursor,
        ShowBookmarksBar, TabId, TabSettings, WindowDisplay, WindowId, system_accent_color,
    },
    hub::Hub,
    page::{PageFrame, PageState, modifier_bits},
    page_accessibility::PageAccessibility,
    page_view::PageView,
    tab_groups::{GroupId, TabGroup},
    theme::{Theme, ThemeRegistry},
    ui_state::UiState,
};
use location_bar::{BookmarkState, LocationBar, LocationBarEvent, ReaderView};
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
        Stop,
        GoBack,
        GoForward,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        NextTab,
        PreviousTab,
        ToggleSidebar,
        ToggleBookmark,
        ToggleBookmarksBar,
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
        AlwaysShowBookmarksBar,
        ShowBookmarksBarOnNewTabPage,
        ShowBookmarksBarOnHover,
        NeverShowBookmarksBar,
        SelectTheme,
        BrowseThemes,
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

const PICTURE_IN_PICTURE_BUTTON: &str = include_str!("browser/picture_in_picture_button.js");
const DEFAULT_SIDEBAR_WIDTH: f32 = 240.;
const MIN_SIDEBAR_WIDTH: f32 = 160.;
const MAX_SIDEBAR_WIDTH: f32 = 480.;
const TOOLBAR_HEIGHT: f32 = 44.;
/// The smallest gap on each side of the location bar. The user drags these gaps to move the window.
const TOOLBAR_DRAG_GAP: f32 = 28.;
const MAX_LOCATION_BAR_WIDTH: f32 = 1400.;
const TRAFFIC_LIGHTS_WIDTH: f32 = 78.;
/// Tabs start at this size until the page area is laid out for the first time.
const DEFAULT_PAGE_SIZE: DeviceSize = DeviceSize {
    width: 1200,
    height: 800,
};

struct Tab {
    id: TabId,
    title: SharedString,
    url: SharedString,
    /// What the location bar shows for `url`. Empty until the engine reports it: a restored tab shows its URL.
    address_text: SharedString,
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
    group: Option<GroupId>,
    /// Pinned tabs come first in the list and are in no group. A pinned tab closes only after the user unpins it.
    pinned: bool,
    /// The dialog shows only while the tab shows.
    dialog: Option<page_dialogs::PageDialog>,
    /// A request to sign in, which waits for `dialog` to close.
    waiting_authentication: Option<crate::engine::AuthenticationRequest>,
    /// The engine has no page for the tab: the tab comes from a restored session, or the engine discarded its page to
    /// free memory. The engine opens the page when the tab shows.
    unloaded: bool,
    /// Oldest first. Only the first prompt shows, and only while the tab shows.
    permission_prompts: Vec<permission_prompts::PendingPermission>,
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
    passkey: Option<passkey_prompt::PasskeyState>,
    /// The engine keeps the tab's history in the profile under this key. A tab of a private window has none.
    history_key: Option<u64>,
    reader_view: ReaderView,
    /// The last script of reader view. Only the result of this script counts.
    reader_view_request: Option<u64>,
    /// The page's accessibility tree, which the browser asks for only while an assistive technology reads the window.
    accessibility: Option<Rc<RefCell<PageAccessibility>>>,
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
    placement: TabPlacement,
    pinned: bool,
    /// The new tab opens behind the active tab and does not become active.
    background: bool,
    /// The new tab reopens this closed tab, with its history.
    closed_tab: Option<TabId>,
    /// The key of the tab's kept history, for a tab that opens again.
    history_key: Option<u64>,
    /// The new tab goes at the end of this group.
    group: Option<GroupId>,
}

impl Tab {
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
            address_text: SharedString::default(),
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
            frame: None,
            favicon: None,
            preview: None,
            cursor: PageCursor::default(),
            page_background: None,
            hovered_link: None,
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
    /// The groups are in no particular order. The tabs of a group are next to each other in `tabs`.
    groups: Vec<TabGroup>,
    next_group_id: u64,
    group_editor: Option<GroupEditor>,
    /// `true` shows the full list. `false` shows the rail of icons.
    sidebar_expanded: bool,
    sidebar_width: f32,
    /// The full list floats over the page while the pointer rests on the rail.
    sidebar_peek: bool,
    peek_task: Option<Task<()>>,
    /// These counters are part of the IDs of the slide animations. So each change starts its slide again.
    sidebar_toggles: usize,
    peek_count: usize,
    sidebar_edge_hovered: bool,
    sidebar_edge_pressed: bool,
    /// Part of the ID of the edge's fade, so each time the edge lights up or goes dark the fade starts again.
    sidebar_edge_fades: usize,
    /// Every window shares the bookmarks.
    bookmarks: Rc<RefCell<Bookmarks>>,
    /// The pointer is over the toolbar or the bookmarks bar. With the on-hover setting, this shows the bookmarks bar.
    bookmarks_bar_hovered: bool,
    /// The bar slides in or out. A bar that slides out still shows until the slide ends.
    bookmarks_bar_slide: Option<bookmarks_bar::BarSlide>,
    bookmarks_bar_slides: usize,
    _bookmarks_bar_slide_end: Option<Task<()>>,
    /// The first settings say whether the bar shows when the window opens. Only later changes slide the bar.
    has_appearance_settings: bool,
    /// The bounds of the last paint, in window coordinates. The menus of the bar's folders open below these bounds.
    bookmarks_bar_bounds: Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    location_bar: Entity<LocationBar>,
    theme: Theme,
    themes: Rc<ThemeRegistry>,
    theme_picker: Option<theme_picker::ThemePicker>,
    bookmark_editor: Option<bookmarks_bar::BookmarkEditor>,
    new_tab_page: new_tab_page::NewTabPage,
    extension_prompt: Option<extensions::ExtensionPromptState>,
    appearance_settings: AppearanceSettings,
    /// The settings also keep the sidebar's width and whether the sidebar is open.
    tab_settings: TabSettings,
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
    /// A context menu or the options of a `<select>` element.
    page_popup: Option<page_popups::PagePopup>,
    history_menu_request: Option<history_menu::HistoryMenuRequest>,
    site_settings: Option<site_settings::SiteSettingsPanel>,
    screenshot: Option<screenshot::Screenshot>,
    /// The value that the window got last. The new tab page shows the window's blur through the page.
    background_appearance: WindowBackgroundAppearance,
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
    split: Option<split::Split>,
    /// The splits whose tabs don't show. Showing either tab of one shows the split again.
    hidden_splits: Vec<split::Split>,
    split_pane: Option<split::SplitPane>,
    hovered_tab: Option<tab_previews::HoveredTab>,
    /// The tab under the pointer, and the place next to it where the dragged tab would go.
    tab_drop_hint: Option<(TabId, sidebar::DropPlace)>,
    tab_drag: tab_drag::TabDrag,
    extension_buttons: extension_buttons::ExtensionButtons,
    extension_sidebars: extension_sidebar::ExtensionSidebars,
    app_menu: app_menu::AppMenu,
    /// The latest is last. A split shows the latest beside the active tab.
    previous_active_tabs: Vec<TabId>,
    /// What extensions last heard of this window.
    window_report: Option<crate::engine::WindowReport>,
    /// The tab that the user moved since the last report.
    moved_tab: Option<TabId>,
    /// The extension's request that opened the window. The window answers it with its first report.
    open_request: Option<u64>,
    /// The extensions' requests to close the window. The window answers them as it closes.
    close_requests: Vec<u64>,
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
        let location_bar = cx.new(|cx| LocationBar::new(window, cx));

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
                    Hub::window_activated(this.window_id, cx);
                    // gpui-component's theme is global. The menus and fields take their colors from the active window,
                    // and that window can be private.
                    this.theme.apply_to_components(cx);
                    cx.refresh_windows();
                }
            }),
        ];
        cx.on_release(|this, cx| this.released(cx)).detach();
        let theme = Theme::default();
        subscriptions.push(cx.observe(&downloads, |_, _, cx| cx.notify()));
        location_bar.update(cx, |location_bar, _| {
            location_bar.set_engine(engine.clone())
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
            groups: Vec::new(),
            next_group_id: 1,
            group_editor: None,
            sidebar_expanded: !sidebar_collapsed,
            sidebar_width: saved_sidebar_width
                .unwrap_or(DEFAULT_SIDEBAR_WIDTH)
                .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH),
            sidebar_peek: false,
            peek_task: None,
            sidebar_toggles: 0,
            peek_count: 0,
            sidebar_edge_hovered: false,
            sidebar_edge_pressed: false,
            sidebar_edge_fades: 0,
            bookmarks,
            bookmarks_bar_hovered: false,
            bookmarks_bar_slide: None,
            bookmarks_bar_slides: 0,
            _bookmarks_bar_slide_end: None,
            has_appearance_settings: false,
            bookmarks_bar_bounds: Rc::default(),
            location_bar,
            theme,
            themes,
            theme_picker: None,
            bookmark_editor: None,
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
            system_accent: system_accent_color(),
            welcome: None,
            welcome_focus: cx.focus_handle(),
            welcome_scroll: gpui::ScrollHandle::new(),
            page_view,
            remote_layer: None,
            page_focus,
            automation_reads_accessibility: false,
            page_popup: None,
            history_menu_request: None,
            site_settings: None,
            screenshot: None,
            background_appearance: WindowBackgroundAppearance::Opaque,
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
            open_request: None,
            close_requests: Vec::new(),
            downloads,
            downloads_panel: None,
            downloads_button: Rc::default(),
            last_find_query: None,
            marked_text: None,
            next_script_request: 0,
            page_state: Rc::default(),
            file_drag_tab: None,
            tab_drag: tab_drag::TabDrag::default(),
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

    fn handle_location_bar_event(
        &mut self,
        _: &Entity<LocationBar>,
        event: &LocationBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            LocationBarEvent::Submit { text, used } => {
                // A private window leaves nothing behind, so the engine does not learn from it.
                if let (Some(engine), Some(used), false) =
                    (&self.engine, used, self.privacy.is_private())
                {
                    engine.record_location_bar_use(used.clone());
                }
                match (&self.engine, self.active_tab) {
                    (Some(engine), Some(tab)) => engine.load_from_location_bar(tab, text),
                    _ => self.open_tab(text, window, cx),
                }
                self.focus_page(window, cx);
            }
            LocationBarEvent::Cancel => self.focus_page(window, cx),
            LocationBarEvent::ToggleBookmark => self.toggle_bookmark(&ToggleBookmark, window, cx),
            LocationBarEvent::ToggleReaderView => {
                self.toggle_reader_view(&ToggleReaderView, window, cx)
            }
            LocationBarEvent::ShowSiteSettings => self.toggle_site_settings(window, cx),
            LocationBarEvent::ResetZoom => self.reset_zoom(&ResetZoom, window, cx),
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
        self.tab_layout() == TabLayout::Sidebar && self.sidebar_expanded
    }

    /// A sidebar that holds the toolbar is always on the left.
    fn sidebar_on_right(&self) -> bool {
        self.tab_layout() == TabLayout::Vertical && self.tab_settings.vertical_tabs_on_right
    }

    fn tab_settings_changed(&mut self, settings: TabSettings, cx: &mut Context<Self>) {
        // Before the settings kept the sidebar's state, Lazybird kept it and always showed the tabs in the sidebar. So
        // copy that state into the settings once.
        let migrated =
            std::mem::replace(&mut self.ui_state.borrow_mut().tab_settings_migrated, true);
        if !migrated {
            let settings = TabSettings {
                vertical_tabs: true,
                vertical_tabs_expanded: self.sidebar_expanded,
                vertical_tabs_expand_on_hover: true,
                vertical_tabs_width: Some(self.sidebar_width as u32),
                ..settings
            };
            self.tab_settings = settings;
            if let Some(engine) = &self.engine {
                engine.set_tab_settings(settings);
            }
            self.save_ui_state(cx);
            return;
        }
        self.tab_settings = settings;
        if settings.vertical_tabs_expanded != self.sidebar_expanded {
            self.sidebar_expanded = settings.vertical_tabs_expanded;
            self.sidebar_toggles += 1;
            self.sidebar_peek = false;
        }
        self.sidebar_width = settings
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

    fn tab_index(&self, tab: TabId) -> Option<usize> {
        self.tabs.iter().position(|candidate| candidate.id == tab)
    }

    fn tab_mut(&mut self, tab: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|candidate| candidate.id == tab)
    }

    fn active_tab(&self) -> Option<&Tab> {
        let active_tab = self.active_tab?;
        self.tabs.iter().find(|tab| tab.id == active_tab)
    }

    fn open_tab(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab_with(text, OpenTab::default(), window, cx);
    }

    fn open_tab_with(
        &mut self,
        text: &str,
        options: OpenTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let engine = self.engine.clone()?;
        if !matches!(self.engine_state, EngineState::Running) {
            return None;
        }

        let (size, scale_factor) = self
            .page_state
            .borrow()
            .last_size()
            .unwrap_or((DEFAULT_PAGE_SIZE, window.scale_factor()));
        let tab = engine.allocate_tab_id();
        let activate = !options.background || self.active_tab.is_none();
        if let Some(closed_tab) = options.closed_tab {
            engine.restore_closed_tab_history(closed_tab, tab);
        }
        let history_key = self.give_history_key(tab, options.history_key);
        engine.create_tab(tab, self.window_id, text, size, scale_factor, activate);
        if options.pinned {
            engine.set_tab_pinned(tab, true);
        }

        let mut new_tab = Tab::new(tab);
        // The engine opens the new tab page for an empty location. The page shows before the engine reports its URL.
        if text.is_empty() {
            new_tab.url = self.new_tab_url(cx);
        }
        new_tab.pinned = options.pinned;
        new_tab.history_key = history_key;
        let group = options.group.filter(|group| self.group(*group).is_some());
        new_tab.group = group;
        let pinned_count = self.pinned_count();
        let after = match (group, options.placement) {
            (Some(group), _) => self.tabs.iter().rposition(|tab| tab.group == Some(group)),
            (None, TabPlacement::After(after)) => self.tab_index(after),
            (None, TabPlacement::Start | TabPlacement::End) => None,
        };
        let index = match (after, options.placement) {
            (Some(index), _) => index + 1,
            (None, TabPlacement::Start) => 0,
            (None, _) if options.pinned => pinned_count,
            (None, _) => self.tabs.len(),
        };
        // Pinned tabs must stay before the other tabs.
        let index = if options.pinned {
            index.min(pinned_count)
        } else {
            index.max(pinned_count)
        };
        self.tabs.insert(index, new_tab);
        if !activate {
            cx.notify();
            return Some(tab);
        }
        self.activate_tab(tab, window, cx);

        // A new tab without a location is for typing a location.
        if text.is_empty() {
            self.focus_location_bar(window, cx);
        } else {
            window.focus(&self.page_focus, cx);
        }
        Some(tab)
    }

    /// Brings the window to the front with the tab, as when the user leaves the tab's picture-in-picture window or clicks
    /// a notification of the tab's page.
    pub fn show_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        // The picture-in-picture window and a notification, which ask for this, don't make the app active.
        cx.activate(true);
        window.activate_window();
        self.activate_tab(tab, window, cx);
    }

    fn activate_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab == Some(tab) {
            return;
        }
        // The site settings panel and the screenshot belong to the tab that was active.
        self.close_site_settings(cx);
        self.close_screenshot(window, cx);
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if self.show_hidden_split(tab, window, cx) {
            return;
        }
        // A tab outside the split shows alone, and the split waits until one of its tabs shows again.
        if self
            .split
            .as_ref()
            .is_some_and(|split| !split.contains(tab))
        {
            self.hide_split(window, cx);
        }

        self.close_page_popup(cx);
        self.close_find_bar(window, cx);
        self.end_composition();
        self.hovered_tab = None;
        let main_pane_tab = self.main_pane_tab();
        if let Some(previous) = self.active_tab.take() {
            // The tab's preview then shows the page as the tab showed it last.
            engine.request_preview(previous);
            self.previous_active_tabs.retain(|other| *other != previous);
            self.previous_active_tabs.push(previous);
            // Both tabs of a split stay shown.
            if !self.is_split(previous) {
                engine.set_tab_active(previous, false);
                let frame = self.tab_mut(previous).and_then(|tab| tab.frame.take());
                if let Some((image, _)) = frame {
                    cx.drop_image(image, Some(window));
                }
            }
        }

        self.active_tab = Some(tab);
        if !self.load_tab(tab, true, window) {
            engine.set_tab_active(tab, true);
        }
        // The main page view shows the left tab of a split, also when the right tab is active.
        if self.main_pane_tab() != main_pane_tab || main_pane_tab.is_none() {
            let cursor = self
                .tabs
                .iter()
                .find(|other| Some(other.id) == self.main_pane_tab())
                .map(|tab| tab.cursor.clone());
            if let Some(page_view) = &self.page_view {
                page_view.set_tab(self.main_pane_tab());
                page_view.set_cursor(&cursor.unwrap_or_default());
            }
            self.page_state.borrow_mut().forget_reported_size();
        }
        if self.active_pane_focus().is_focused(window) {
            engine.set_tab_focused(tab, true);
        }
        self.permission_prompt_shown(tab);

        let (url, address_text) = self
            .active_tab()
            .map(|tab| (tab.url.clone(), tab.address_text.clone()))
            .unwrap_or_default();
        let (url, address_text) = self.location_bar_address(&url, &address_text, cx);
        let (url, address_text) = (url.to_owned(), address_text.to_owned());
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_url(&url, &address_text, window, cx)
        });
        self.sync_location_bar(cx);
        if self.active_tab_shows_new_tab_page() {
            self.new_tab_page_shown(window, cx);
        }
        cx.notify();
    }

    fn close_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let history = self.remember_closed_tab(tab, cx);
        if let Some(engine) = &self.engine {
            engine.close_tab(tab, history);
        }
        // The engine answers with `TabClosed`. Then `remove_tab` does not find the tab and does nothing.
        self.remove_tab(tab, window, cx);
    }

    fn remove_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tab_index(tab) else {
            return;
        };
        if self
            .site_settings
            .as_ref()
            .is_some_and(|panel| panel.tab() == tab)
        {
            self.close_site_settings(cx);
        }
        self.close_screenshot_of(tab, window, cx);
        let removed = self.tabs.remove(index);
        self.prune_groups();
        self.previous_active_tabs.retain(|other| *other != tab);
        self.hidden_splits.retain(|split| !split.contains(tab));
        // Closing either tab of a split ends the split. The other tab stays shown if it was the active tab.
        if self.split.as_ref().is_some_and(|split| split.contains(tab)) {
            self.split = None;
            if let Some(engine) = &self.engine {
                engine.set_split_tab(self.window_id, None);
                if let Some(active) = self.active_tab.filter(|active| *active != tab) {
                    engine.set_tab_active(active, true);
                    if let Some(page_view) = &self.page_view {
                        page_view.set_tab(Some(active));
                    }
                    self.page_state.borrow_mut().forget_reported_size();
                }
            }
            if let Some(view) = self.split_pane.as_ref().and_then(|pane| pane.view.as_ref()) {
                view.set_tab(None);
            }
        }
        if self
            .find_bar
            .as_ref()
            .is_some_and(|bar| bar.tab_id() == tab)
        {
            self.find_bar = None;
        }
        if self
            .hovered_tab
            .as_ref()
            .is_some_and(|hovered| hovered.tab_id() == tab)
        {
            self.hovered_tab = None;
        }
        for image in removed
            .frame
            .map(|(image, _)| image)
            .into_iter()
            .chain(removed.favicon)
            .chain(removed.preview)
        {
            cx.drop_image(image, Some(window));
        }

        if self.active_tab == Some(tab) {
            self.close_page_popup(cx);
            self.active_tab = None;
            // The tab below the closed tab becomes active. At the end of the list, the tab above it becomes active.
            let next = self
                .tabs
                .get(index)
                .or_else(|| self.tabs.last())
                .map(|tab| tab.id);
            match next {
                Some(next) => self.activate_tab(next, window, cx),
                None => {
                    if let Some(page_view) = &self.page_view {
                        page_view.set_tab(None);
                    }
                    self.location_bar.update(cx, |location_bar, cx| {
                        location_bar.set_url("", "", window, cx)
                    })
                }
            }
        }
        // A window closes when its last tab closes, unless it is the only window.
        if self.tabs.is_empty() && Hub::global(cx).window_count() > 1 {
            window.remove_window();
        }
        cx.notify();
    }

    /// When the page shows a dialog, the dialog gets the keyboard.
    pub(super) fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        if self.shows_welcome() {
            window.focus(&self.welcome_focus, cx);
            return;
        }
        let focus_handle = self.location_bar.focus_handle(cx);
        window.focus(&focus_handle, cx);
        self.location_bar
            .update(cx, |location_bar, cx| location_bar.select_all(window, cx));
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

    fn cycle_tabs(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.active_tab.and_then(|tab| self.tab_index(tab)) else {
            return;
        };
        let count = self.tabs.len() as isize;
        let next = (index as isize + offset).rem_euclid(count) as usize;
        let next = self.tabs[next].id;
        self.activate_tab(next, window, cx);
        self.focus_active_tab(window, cx);
    }

    /// Saves only after the state stops changing for a moment. For example, the state changes all the time while the
    /// user drags the sidebar's edge.
    pub(super) fn save_ui_state(&mut self, cx: &mut Context<Self>) {
        let state = {
            let mut ui_state = self.ui_state.borrow_mut();
            ui_state.sidebar_width = Some(self.sidebar_width);
            ui_state.sidebar_collapsed = !self.sidebar_expanded;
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
            this.update(cx, |this, _| {
                let settings = TabSettings {
                    vertical_tabs_expanded: this.sidebar_expanded,
                    vertical_tabs_width: Some(this.sidebar_width as u32),
                    ..this.tab_settings
                };
                if settings != this.tab_settings
                    && this.ui_state.borrow().tab_settings_migrated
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
        let state = crate::MenuState {
            show_bookmarks_bar: self.appearance_settings.show_bookmarks_bar,
            devtools_running: Hub::global(cx).devtools_port().is_some(),
        };
        crate::set_menus(cx, &state);
    }

    pub(super) fn active_tab_is_new_tab_page(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| new_tab_page::is_new_tab_page(&tab.url))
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
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::reset_zoom))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_bookmark))
            .on_action(cx.listener(Self::toggle_bookmarks_bar))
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

        let title = self
            .active_tab()
            .map(|tab| self.shown_tab_title(tab).to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Lazybird".into());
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
            .on_key_down(cx.listener(Self::handle_popup_typeahead))
            .map(|this| self.follow_tab_drags(this, cx))
            // The welcome screen keeps the user until they start browsing.
            .when(!self.shows_welcome(), |this| {
                self.on_browser_actions(this, cx)
            })
            .on_action(cx.listener(Self::toggle_theme_picker))
            .on_action(cx.listener(Self::browse_zed_themes))
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .when(self.tab_layout() == TabLayout::Horizontal, |this| {
                this.child(self.render_tab_strip(theme, cx))
            })
            .when(!self.toolbar_in_sidebar(), |this| {
                this.child(
                    div()
                        .id("top-bars")
                        .flex_none()
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            if *hovered
                                && !this.bookmarks_bar_hovered
                                && this.appearance_settings.show_bookmarks_bar
                                    == ShowBookmarksBar::OnHover
                            {
                                this.bookmarks_bar_hovered = true;
                                this.slide_bookmarks_bar(false, cx);
                                cx.notify();
                            }
                        }))
                        .child(self.render_toolbar(
                            theme,
                            self.tab_layout() == TabLayout::Horizontal,
                            cx,
                        )),
                )
            })
            .child({
                let has_sidebar = self.tab_layout() != TabLayout::Horizontal;
                let mut sidebar = has_sidebar.then(|| self.render_sidebar(theme, cx));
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
                    .when(self.bookmarks_bar_hovered, |this| {
                        this.on_mouse_move(cx.listener(
                            |this, event: &gpui::MouseMoveEvent, _, cx| {
                                if !this.bookmarks_bar_bounds.get().contains(&event.position) {
                                    this.end_bookmarks_bar_hover(cx);
                                }
                            },
                        ))
                    })
                    .when(!on_right, |this| this.children(sidebar.take()))
                    .child(self.render_page_column(theme, window, cx))
                    .children(sidebar)
                    .when(has_sidebar, |this| {
                        this.children(self.render_sidebar_peek(theme, cx))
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
            .children(self.render_extension_prompt(theme, cx))
    }
}

/// The favicon of Ladybird's about:extensions page. So the toolbar button looks like the page that it opens. GPUI tints
/// this icon as it tints Lucide's icons.
pub(super) const EXTENSIONS_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 4.5h3a1.5 1.5 0 1 1 3 0h3v3a1.5 1.5 0 1 1 0 3v3h-9z"/></svg>"#;

fn move_window(event: &gpui::MouseDownEvent, window: &mut Window, _: &mut gpui::App) {
    if event.click_count == 2 {
        window.titlebar_double_click();
    } else {
        window.start_window_move();
    }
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
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.sidebar)
        .text_color(theme.muted_text)
        .child(text.into())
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
