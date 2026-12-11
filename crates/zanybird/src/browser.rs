//! The browser window: a toolbar across the top, the bookmarks bar under it, the tabs in a sidebar on the left, and the
//! active tab's page.

mod app_menu;
mod automation;
mod bookmarks_bar;
mod extension_buttons;
mod extensions;
mod find_bar;
mod new_tab_page;
mod page_bubbles;
mod page_dialogs;
mod page_popups;
mod passkey_prompt;
mod permission_prompts;
mod screenshot;
mod sidebar;
mod site_settings;
mod split;
mod swipe;
mod tab_previews;
mod tab_strip;
mod tabs;
mod text_input;
mod theme_picker;
mod windows;

pub use automation::Automation;
pub use windows::{Privacy, WindowContents};

use std::{cell::RefCell, num::NonZeroU32, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    AnyElement, Context, CursorStyle, Entity, FocusHandle, Focusable as _, ImageFrame,
    KeyDownEvent, KeyUpEvent, MouseButton, RenderImage, SharedString, Subscription, Task, Window,
    WindowBackgroundAppearance, actions, div, prelude::*, px,
};
use gpui_component::{Icon, input::InputState};
use gpui_kit_assets::IconName;

use crate::{
    bookmarks::Bookmarks,
    engine::{
        AppearanceSettings, DeviceSize, EditCommand, Engine, EngineEvent, Frame, KeyEventKind,
        ShowBookmarksBar, TabId, TabSettings, WindowId, Zoom, system_accent_color,
    },
    hub::Hub,
    location_bar::{BookmarkState, LocationBar, LocationBarEvent},
    page::{PageFrame, PageState, modifier_bits, page, synchronized_page_size_tracker},
    page_view::PageView,
    tab_groups::{GroupId, TabGroup},
    theme::{LADYBIRD_DARK, LADYBIRD_LIGHT, Theme, ThemeRegistry, appearance_is_dark},
    ui_state::UiState,
};

actions!(
    zanybird,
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
        Minimize,
        AlwaysShowBookmarksBar,
        ShowBookmarksBarOnNewTabPage,
        ShowBookmarksBarOnHover,
        NeverShowBookmarksBar,
        SelectTheme,
        OpenSettings,
        ShowHistory,
        ShowExtensions,
        FindInPage,
        FindNext,
        FindPrevious,
        ShowDownloads,
        TakeScreenshot,
        ToggleSplitView,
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

const DEFAULT_SIDEBAR_WIDTH: f32 = 240.;
const MIN_SIDEBAR_WIDTH: f32 = 160.;
const MAX_SIDEBAR_WIDTH: f32 = 480.;
const TOOLBAR_HEIGHT: f32 = 44.;
/// The least room between the toolbar's buttons and the location bar, and after the location bar, which moves the
/// window when dragged.
const TOOLBAR_DRAG_GAP: f32 = 28.;
/// The widest the location bar gets.
const MAX_LOCATION_BAR_WIDTH: f32 = 1400.;
/// Room for the window's traffic lights at the start of the toolbar.
const TRAFFIC_LIGHTS_WIDTH: f32 = 78.;
/// The page size that tabs start with before the page area is first laid out.
const DEFAULT_PAGE_SIZE: DeviceSize = DeviceSize {
    width: 1200,
    height: 800,
};

struct Tab {
    id: TabId,
    title: SharedString,
    url: SharedString,
    is_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    /// The newest frame, which only the active tab keeps.
    frame: Option<(Arc<RenderImage>, f32)>,
    favicon: Option<Arc<RenderImage>>,
    /// A picture of the page as it last showed, for the tab's preview.
    preview: Option<Arc<RenderImage>>,
    cursor: CursorStyle,
    hovered_link: Option<SharedString>,
    group: Option<GroupId>,
    /// Pinned tabs come first, in no group, and only close once unpinned.
    pinned: bool,
    /// What the page asks of the user, which shows while the tab does.
    dialog: Option<page_dialogs::PageDialog>,
    /// A tab of a restored session that the engine has not opened yet, which it does once the tab is shown.
    unloaded: bool,
    /// What the page asks to use, oldest first, of which the first shows while the tab does.
    permission_prompts: Vec<permission_prompts::PendingPermission>,
    /// What the page's focused field tells an input method.
    input_method: crate::engine::InputMethodState,
    /// How much the page is zoomed, as a factor of its size.
    zoom: f64,
    /// What the tab shows that its page does, as play sound or use the camera.
    indicators: crate::engine::TabIndicators,
    /// Whether the tab's sound is muted, as it shows, which changes as soon as the user mutes the tab.
    muted: bool,
    /// Whether the engine said last that the tab's sound is muted.
    engine_muted: bool,
    /// The step of a WebAuthn ceremony of the page, as signing in with a passkey, which shows while the tab does.
    passkey: Option<passkey_prompt::PasskeyState>,
}

/// Where a new tab goes, and how it starts.
#[derive(Clone, Copy, Default)]
struct OpenTab {
    /// The tab to put it after, rather than at the end of the list.
    after: Option<TabId>,
    pinned: bool,
    /// Whether it opens behind the active tab, rather than becoming it.
    background: bool,
}

impl Tab {
    fn new(id: TabId) -> Self {
        Self {
            id,
            title: "New Tab".into(),
            url: SharedString::default(),
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
            frame: None,
            favicon: None,
            preview: None,
            cursor: CursorStyle::Arrow,
            hovered_link: None,
            group: None,
            pinned: false,
            dialog: None,
            unloaded: false,
            permission_prompts: Vec::new(),
            input_method: Default::default(),
            zoom: 1.,
            indicators: Default::default(),
            muted: false,
            engine_muted: false,
            passkey: None,
        }
    }
}

/// Where the tabs are, as the Tabs section of the settings says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabLayout {
    /// Along the top of the window.
    Horizontal,
    /// In a sidebar, under the toolbar.
    Vertical,
    /// In a sidebar that also holds the toolbar while it is open.
    Sidebar,
}

enum EngineState {
    Starting,
    Running,
    Failed(SharedString),
    Stopped,
}

pub struct Browser {
    /// The window's name for the engine, whose tabs it shows.
    window_id: WindowId,
    /// Whether the window's tabs are in the private session.
    privacy: Privacy,
    /// What the window opens once the engine is ready.
    pending_contents: Option<WindowContents>,
    engine: Option<Engine>,
    engine_state: EngineState,
    tabs: Vec<Tab>,
    active_tab: Option<TabId>,
    /// The groups of the tabs, in no particular order. The tabs of a group are next to each other in `tabs`.
    groups: Vec<TabGroup>,
    next_group_id: u64,
    group_editor: Option<GroupEditor>,
    /// Whether the sidebar shows the full list, rather than the rail of icons.
    sidebar_expanded: bool,
    /// How wide the full list is, which the user sets by dragging its edge.
    sidebar_width: f32,
    /// Whether the full list floats over the page, while the pointer rests on the rail.
    sidebar_peek: bool,
    peek_task: Option<Task<()>>,
    /// Counts the times the sidebar was switched, and the times the list slid out over the page, which start their
    /// slides over.
    sidebar_toggles: usize,
    peek_count: usize,
    /// The bookmarks, which every window shares.
    bookmarks: Rc<RefCell<Bookmarks>>,
    /// Whether the pointer is over the toolbar or the bookmarks bar, which shows the bar when the settings say to show it
    /// on hover.
    bookmarks_bar_hovered: bool,
    /// Where the bookmarks bar is in the window, as last painted, which the menus of its folders open under.
    bookmarks_bar_bounds: Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    location_bar: Entity<LocationBar>,
    theme: Theme,
    themes: Rc<ThemeRegistry>,
    theme_picker: Option<theme_picker::ThemePicker>,
    bookmark_editor: Option<bookmarks_bar::BookmarkEditor>,
    new_tab_page: new_tab_page::NewTabPage,
    extension_prompt: Option<extensions::ExtensionPromptState>,
    /// The Appearance section of the settings, which the chrome follows.
    appearance_settings: AppearanceSettings,
    /// The Tabs section of the settings, which say where the tabs are. The sidebar's width and whether it is open are
    /// kept there too.
    tab_settings: TabSettings,
    system_accent: gpui::Hsla,
    /// The native view that shows the active tab's page from the Compositor's remote layer.
    page_view: Option<PageView>,
    /// The CoreAnimation context the page view shows, if any. Without one, the page area paints copies of the frames.
    remote_layer: Option<NonZeroU32>,
    /// Focused while keys go to the page. It belongs to the page view when there is one.
    page_focus: FocusHandle,
    /// A context menu, or the options of a `<select>`, over the page.
    page_popup: Option<page_popups::PagePopup>,
    site_settings: Option<site_settings::SiteSettingsPanel>,
    /// The screenshot that the user takes of the active tab's page.
    screenshot: Option<screenshot::Screenshot>,
    /// What the window was last told to draw behind its contents: the blur that the new tab page shows through.
    background_appearance: WindowBackgroundAppearance,
    notice: Option<page_popups::Notice>,
    /// The title of the element that the pointer rests on, and the message of a form control that did not take what
    /// the user entered.
    tooltip: Option<page_bubbles::PageBubble>,
    validation_message: Option<page_bubbles::PageBubble>,
    /// The Paste button of a page that asks to read the clipboard.
    paste_prompt: Option<page_bubbles::PastePrompt>,
    /// A swipe through the active tab's history, while the user makes it.
    swipe: Option<swipe::Swipe>,
    find_bar: Option<find_bar::FindBar>,
    split: Option<split::Split>,
    split_pane: Option<split::SplitPane>,
    hovered_tab: Option<tab_previews::HoveredTab>,
    /// Where the tab being dragged in the sidebar would go, which the tab under the pointer says.
    tab_drop_hint: Option<(TabId, sidebar::DropPlace)>,
    extension_buttons: extension_buttons::ExtensionButtons,
    app_menu: app_menu::AppMenu,
    /// The tabs that were active before, the latest last, which a split shows beside the active one.
    previous_active_tabs: Vec<TabId>,
    downloads: Entity<crate::downloads::Downloads>,
    /// What the find bar looked for last, which it starts with when it opens again.
    last_find_query: Option<String>,
    /// What an input method composes, in which tab's page.
    marked_text: Option<(TabId, String)>,
    /// Numbers the scripts run in pages, whose results come back with the number.
    next_script_request: u64,
    page_state: Rc<RefCell<PageState>>,
    /// Resizes the page together with the window.
    resize_sync: Rc<crate::resize_sync::ResizeSync>,
    /// What the browser remembers of its interface, which every window shares.
    ui_state: Rc<RefCell<UiState>>,
    save_ui_state: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// The popover that names, colors, ungroups or closes a tab group.
struct GroupEditor {
    group: GroupId,
    /// Where the editor's top left corner is, in the window.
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
        let engine_is_running = hub.is_running();
        if let Some(engine) = &engine {
            engine.open_window(window_id, privacy.is_private());
        }
        if let Some(handle) = window.window_handle().downcast::<Self>() {
            Hub::register_window(window_id, handle, cx);
        }
        // A window that opens once the engine runs starts with the settings that it would have been told.
        if engine_is_running {
            cx.defer_in(window, |this, window, cx| this.engine_started(window, cx));
        }

        // NB: A test has no Compositor to show pages, and builds no AppKit views off the main thread, so its pages are
        //     the copies of their frames.
        let page_view = engine.clone().filter(|_| !cx.is_test()).and_then(|engine| {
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
                // Clicking into the left pane of a split makes its tab the active one.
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
                // A menu that the page opened has the keyboard for the page, which would close the menu on losing it.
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
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    Hub::window_activated(this.window_id, cx);
                    // The menus and fields take their colors from the window the user works in, which may be private.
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
            bookmarks,
            bookmarks_bar_hovered: false,
            bookmarks_bar_bounds: Rc::default(),
            location_bar,
            theme,
            themes: Rc::new(ThemeRegistry::load()),
            theme_picker: None,
            bookmark_editor: None,
            new_tab_page: Default::default(),
            extension_prompt: None,
            appearance_settings: AppearanceSettings::default(),
            // Until the engine says otherwise, the tabs are where they were last time.
            tab_settings: TabSettings {
                vertical_tabs: true,
                vertical_tabs_expanded: !sidebar_collapsed,
                vertical_tabs_expand_on_hover: true,
                vertical_tabs_width: saved_sidebar_width.map(|width| width as u32),
                ..Default::default()
            },
            system_accent: system_accent_color(),
            page_view,
            remote_layer: None,
            page_focus,
            page_popup: None,
            site_settings: None,
            screenshot: None,
            background_appearance: WindowBackgroundAppearance::Opaque,
            notice: None,
            tooltip: None,
            validation_message: None,
            paste_prompt: None,
            swipe: None,
            find_bar: None,
            split: None,
            split_pane: None,
            hovered_tab: None,
            tab_drop_hint: None,
            extension_buttons: Default::default(),
            app_menu: Default::default(),
            previous_active_tabs: Vec::new(),
            downloads,
            last_find_query: None,
            marked_text: None,
            next_script_request: 0,
            page_state: Rc::default(),
            resize_sync: crate::resize_sync::ResizeSync::new(window_id),
            ui_state,
            save_ui_state: None,
            _subscriptions: subscriptions,
        };
        this.update_theme(window, cx);
        this
    }

    pub fn handle_engine_event(
        &mut self,
        event: EngineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Frames come too often to log, and scripts' results can be long.
        if !matches!(
            event,
            EngineEvent::FrameReady(_) | EngineEvent::ScriptResult { .. }
        ) {
            log::debug!("{event:?}");
        }
        match event {
            EngineEvent::Ready(Ok(())) => {
                self.engine_state = EngineState::Running;
                if let Some(engine) = &self.engine {
                    // The engine did not hear of the window before it ran.
                    engine.open_window(self.window_id, self.privacy.is_private());
                    engine.set_system_appearance(window_is_dark(window));
                    engine.send_downloads();
                }
                self.open_pending_contents(window, cx);
            }
            EngineEvent::Ready(Err(error)) => {
                self.engine_state = EngineState::Failed(error.into());
            }
            EngineEvent::Stopped(exit_code) => {
                log::info!("The engine stopped with exit code {exit_code}");
                // An engine that ran stops when the app quits, or when the process is asked to end, as by SIGTERM,
                // which the engine handles. The browser has nothing to show without it either way.
                if matches!(self.engine_state, EngineState::Running) {
                    cx.quit();
                }
                if !matches!(self.engine_state, EngineState::Failed(_)) {
                    self.engine_state = EngineState::Stopped;
                }
                self.tabs.clear();
                self.active_tab = None;
                self.groups.clear();
                self.group_editor = None;
                if let Some(page_view) = &self.page_view {
                    page_view.set_tab(None);
                    page_view.set_remote_layer(None);
                }
                self.remote_layer = None;
            }
            EngineEvent::TabOpened {
                tab,
                opener,
                activate,
                ..
            } => {
                let index = opener
                    .and_then(|opener| self.tab_index(opener))
                    .map_or(self.tabs.len(), |index| index + 1)
                    .max(self.pinned_count());
                // A tab that a page opens joins the group of the page's tab, next to it.
                let mut new_tab = Tab::new(tab);
                new_tab.group = opener
                    .and_then(|opener| self.tabs.iter().find(|tab| tab.id == opener))
                    .and_then(|opener| opener.group);
                self.tabs.insert(index, new_tab);
                if activate || self.active_tab.is_none() {
                    self.activate_tab(tab, window, cx);
                }
            }
            EngineEvent::TabClosed(tab) => self.remove_tab(tab, window, cx),
            EngineEvent::TitleChanged(tab, title) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.title = title.into();
                }
            }
            EngineEvent::UrlChanged(tab, url) => {
                // The still of a page that another took the place of is of nothing there now.
                if self
                    .tabs
                    .iter()
                    .any(|candidate| candidate.id == tab && *candidate.url != *url)
                {
                    self.close_screenshot_of(tab, window, cx);
                }
                let is_active = self.active_tab == Some(tab);
                let was_new_tab_page = self
                    .tabs
                    .iter()
                    .find(|candidate| candidate.id == tab)
                    .is_some_and(|tab| new_tab_page::is_new_tab_page(&tab.url));
                if let Some(tab) = self.tab_mut(tab) {
                    tab.url = url.clone().into();
                }
                if is_active {
                    self.location_bar.update(cx, |location_bar, cx| {
                        location_bar.set_url(&url, window, cx)
                    });
                    if new_tab_page::is_new_tab_page(&url) && !was_new_tab_page {
                        self.new_tab_page_shown(window, cx);
                    }
                }
            }
            EngineEvent::LoadingChanged(tab, is_loading) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.is_loading = is_loading;
                }
                // A page that loaded has other matches.
                if !is_loading {
                    self.refresh_find(tab, cx);
                }
            }
            EngineEvent::NavigationChanged {
                tab,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                }
            }
            EngineEvent::FrameReady(tab) => {
                let Some(frame) = self
                    .engine
                    .as_ref()
                    .and_then(|engine| engine.take_frame(tab))
                else {
                    return;
                };
                if self.shows_remote_layer() {
                    return;
                }
                // Only the active tab is shown, and the engine sends a tab its frame again when it becomes active.
                if self.active_tab != Some(tab) {
                    return;
                }
                let scale_factor = frame.device_pixel_ratio;
                log::debug!(
                    "Frame of tab {tab}: {}x{} at {scale_factor}x",
                    frame.width,
                    frame.height
                );
                let Some(image) = render_image(frame) else {
                    return;
                };
                let previous = self
                    .tab_mut(tab)
                    .and_then(|tab| tab.frame.replace((image, scale_factor)));
                // Each frame is a texture of its own, which has to go once the next frame replaces it.
                if let Some((previous, _)) = previous {
                    cx.drop_image(previous, Some(window));
                }
            }
            EngineEvent::FaviconChanged(tab, favicon) => {
                let favicon = favicon.and_then(render_image);
                let previous = self
                    .tab_mut(tab)
                    .and_then(|tab| std::mem::replace(&mut tab.favicon, favicon));
                if let Some(previous) = previous {
                    cx.drop_image(previous, Some(window));
                }
            }
            EngineEvent::CursorChanged(tab, cursor) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.cursor = cursor;
                }
                if self.main_pane_tab() == Some(tab)
                    && let Some(page_view) = &self.page_view
                {
                    page_view.set_cursor(cursor);
                }
                self.split_tab_cursor_changed(tab, cursor);
                self.extension_popup_cursor_changed(tab, cursor);
            }
            EngineEvent::RemoteLayerChanged(_, context_id) => {
                match &self.page_view {
                    Some(page_view) => {
                        page_view.set_remote_layer(context_id);
                        self.remote_layer = context_id;
                    }
                    None => self.remote_layer = None,
                }
                log::info!(
                    "The page area shows {}",
                    match self.remote_layer {
                        Some(context_id) => format!("the Compositor's remote layer ({context_id})"),
                        None => "copies of the frames".into(),
                    }
                );
                // The engine sends the frames again once it has no remote layer.
                if self.shows_remote_layer() {
                    self.drop_frames(window, cx);
                }
            }
            EngineEvent::SplitLayerChanged(_, layer) => self.split_layer_changed(layer),
            EngineEvent::ExtensionActions {
                actions,
                has_extensions,
            } => self.extension_actions_changed(actions, has_extensions, window, cx),
            EngineEvent::ExtensionPopup {
                event,
                popup_tab,
                owner_tab,
                width,
                height,
            } => self.extension_popup_changed(
                event,
                popup_tab,
                owner_tab,
                (width, height),
                window,
                cx,
            ),
            EngineEvent::ExtensionPopupLayerChanged(_, layer) => {
                self.extension_popup_layer_changed(layer)
            }
            EngineEvent::TabPreview(tab, preview) => {
                let preview = preview.and_then(render_image);
                self.set_tab_preview(tab, preview, window, cx)
            }
            EngineEvent::LinkHovered(tab, url) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.hovered_link = url.map(Into::into);
                }
            }
            EngineEvent::ContextMenu(tab, menu) => self.show_context_menu(tab, menu, window, cx),
            EngineEvent::SelectDropdown(tab, dropdown) => {
                self.show_select_dropdown(tab, dropdown, window, cx)
            }
            EngineEvent::SelectDropdownClosed(tab) => self.page_closed_select_dropdown(tab, cx),
            EngineEvent::ChooseSavePath {
                request,
                suggested_path,
            } => self.choose_save_path(request, suggested_path, window, cx),
            EngineEvent::DownloadFinished { name, path } => {
                let message = if name.is_empty() {
                    "Download finished".to_string()
                } else {
                    format!("Downloaded {name}")
                };
                self.show_notice(message, Some(path), window, cx);
            }
            EngineEvent::Error(message) => {
                log::error!("{message}");
                self.show_notice(message, None, window, cx);
            }
            EngineEvent::Dialog(tab, dialog) => self.show_dialog(tab, dialog, window, cx),
            EngineEvent::FilePicker {
                tab,
                allow_multiple,
                accept,
            } => self.show_file_picker(tab, allow_multiple, accept, window, cx),
            EngineEvent::DatePicker(tab, request) => {
                self.show_date_picker(tab, request, window, cx)
            }
            EngineEvent::ColorPicker(tab, color) => self.show_color_picker(tab, color, window, cx),
            EngineEvent::TopSites(pages) => self.set_top_sites(pages, cx),
            EngineEvent::ChooseExtensionFile => self.choose_extension_file(window, cx),
            EngineEvent::ExtensionPrompt(prompt) => self.show_extension_prompt(prompt, window, cx),
            EngineEvent::Notice { title, text } => {
                let message = if title.is_empty() {
                    text
                } else {
                    format!("{title}: {text}")
                };
                self.show_notice(message, None, window, cx);
            }
            EngineEvent::InputMethodState(tab, state) => {
                self.input_method_state_changed(tab, state)
            }
            EngineEvent::ZoomChanged(tab, zoom) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.zoom = zoom;
                }
            }
            EngineEvent::PasskeyPrompt(tab, prompt) => {
                self.show_passkey_prompt(tab, prompt, window, cx)
            }
            EngineEvent::PasskeyPhoneState(tab, state) => {
                self.passkey_phone_state_changed(tab, state, cx)
            }
            EngineEvent::Screenshot {
                tab,
                request,
                image,
            } => self.screenshot_taken(tab, request, image, window, cx),
            EngineEvent::SiteSettings(tab, settings) => {
                self.site_settings_changed(tab, settings, cx)
            }
            EngineEvent::PasskeyPromptDismissed(tab) => {
                self.dismiss_passkey_prompt(tab, window, cx)
            }
            EngineEvent::DevToolsChanged(port) => {
                self.update_menus(cx);
                if let Some(port) = port {
                    self.show_notice(
                        format!("The developer tools listen on localhost:{port}"),
                        None,
                        window,
                        cx,
                    );
                }
            }
            EngineEvent::TabIndicators {
                tab,
                indicators,
                muted,
            } => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.indicators = indicators;
                    tab.muted = muted;
                    tab.engine_muted = muted;
                }
            }
            EngineEvent::ExternalUrlConfirmation(tab, request) => {
                self.show_external_url_confirmation(tab, request, window, cx)
            }
            EngineEvent::PasteConfirmation {
                tab,
                request,
                position,
            } => self.show_paste_prompt(tab, request, position, window, cx),
            EngineEvent::PasteConfirmationCancelled { tab, request } => {
                self.cancel_paste_prompt(tab, request)
            }
            EngineEvent::ValidationMessage {
                tab,
                position,
                message,
            } => self.show_validation_message(tab, position, message, window, cx),
            EngineEvent::TooltipChanged {
                tab,
                position,
                text,
            } => self.tooltip_changed(tab, position, text, window, cx),
            EngineEvent::PermissionPrompt(tab, prompt) => {
                self.show_permission_prompt(tab, prompt, cx)
            }
            EngineEvent::PermissionPromptCancelled { tab, request } => {
                self.cancel_permission_prompt(tab, request, cx)
            }
            EngineEvent::Suggestions { query, suggestions } => {
                self.location_bar.update(cx, |location_bar, cx| {
                    location_bar.set_suggestions(query, suggestions, cx)
                })
            }
            EngineEvent::AppearanceSettings(settings) => {
                self.appearance_settings = settings;
                self.update_theme(window, cx);
                self.update_menus(cx);
            }
            EngineEvent::TabSettings(settings) => self.tab_settings_changed(settings, cx),
            EngineEvent::SwipeAvailable { tab, gesture, back } => {
                self.swipe_available(tab, gesture, back, window, cx)
            }
            EngineEvent::FindResult {
                tab,
                current_match,
                match_count,
            } => self.find_result(tab, current_match, match_count, cx),
            EngineEvent::ScriptResult {
                tab,
                request_id,
                text,
            } => {
                self.script_result(tab, request_id, text, cx);
            }
            EngineEvent::DownloadChanged(download) => self
                .downloads
                .update(cx, |downloads, cx| downloads.update(download, cx)),
            EngineEvent::DownloadRemoved(id) => self
                .downloads
                .update(cx, |downloads, cx| downloads.remove(id, cx)),
        }
        self.sync_location_bar(cx);
        cx.notify();
    }

    fn appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The user may have changed the accent color along with the appearance.
        self.system_accent = system_accent_color();
        if let Some(engine) = &self.engine {
            engine.set_system_appearance(window_is_dark(window));
        }
        self.update_theme(window, cx);
    }

    /// Whether the chrome takes the dark appearance, as the settings and the system say.
    fn chrome_is_dark(&self, window: &Window) -> bool {
        appearance_is_dark(
            self.appearance_settings.interface_theme,
            window.appearance(),
        )
    }

    /// The name of the theme chosen for the appearance the chrome takes.
    pub(super) fn chosen_theme_name(&self, window: &Window) -> SharedString {
        let ui_state = self.ui_state.borrow();
        if self.chrome_is_dark(window) {
            ui_state
                .dark_theme
                .clone()
                .unwrap_or_else(|| LADYBIRD_DARK.into())
                .into()
        } else {
            ui_state
                .light_theme
                .clone()
                .unwrap_or_else(|| LADYBIRD_LIGHT.into())
                .into()
        }
    }

    /// The colors of the theme with this name, or of Ladybird's own theme for the chrome's appearance.
    pub(super) fn theme_named(&self, name: &str, window: &Window) -> Theme {
        let is_dark = self.chrome_is_dark(window);
        let entry = self.themes.find(name);
        match entry.and_then(|entry| entry.colors) {
            Some(colors) => colors,
            None => Theme::ladybird(
                entry.map_or(is_dark, |entry| entry.is_dark),
                Some(&self.appearance_settings.color_theme),
                self.system_accent,
            ),
        }
    }

    /// Shows the chrome in the theme chosen for its appearance.
    pub fn update_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.chosen_theme_name(window);
        let theme = self.theme_named(&name, window);
        self.set_theme(theme, cx);
    }

    /// Shows the chrome in these colors, as the theme picker does while the user moves through the themes.
    pub(super) fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        // A private window is violet whatever the theme, as Ladybird's are, and leaves the downloads window be.
        let theme = match self.privacy {
            Privacy::Normal => {
                self.downloads
                    .update(cx, |downloads, cx| downloads.set_theme(theme, cx));
                theme
            }
            Privacy::Private => theme.private(),
        };
        self.theme = theme;
        theme.apply_to_components(cx);
        self.location_bar
            .update(cx, |location_bar, cx| location_bar.set_theme(theme, cx));
        cx.notify();
    }

    /// Tells the location bar whether the active tab's page can be bookmarked, and whether it is.
    pub(super) fn sync_location_bar(&mut self, cx: &mut Context<Self>) {
        let state = BookmarkState {
            can_bookmark: self.active_tab().is_some_and(|tab| can_bookmark(&tab.url)),
            is_bookmarked: self.active_tab_is_bookmarked(),
        };
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_bookmark_state(state, cx)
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
            LocationBarEvent::Submit(text) => {
                match (&self.engine, self.active_tab) {
                    (Some(engine), Some(tab)) => engine.load(tab, text),
                    _ => self.open_tab(text, window, cx),
                }
                self.focus_page(window, cx);
            }
            LocationBarEvent::Cancel => self.focus_page(window, cx),
            LocationBarEvent::ToggleBookmark => self.toggle_bookmark(&ToggleBookmark, window, cx),
            LocationBarEvent::ShowSiteSettings => self.toggle_site_settings(window, cx),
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

    /// Whether the open sidebar holds the toolbar, which leaves no toolbar row.
    fn toolbar_in_sidebar(&self) -> bool {
        self.tab_layout() == TabLayout::Sidebar && self.sidebar_expanded
    }

    /// Whether the sidebar is on the right of the page. With the toolbar in it, it is always on the left.
    fn sidebar_on_right(&self) -> bool {
        self.tab_layout() == TabLayout::Vertical && self.tab_settings.vertical_tabs_on_right
    }

    fn tab_settings_changed(&mut self, settings: TabSettings, cx: &mut Context<Self>) {
        // Zanybird kept the sidebar's state itself before the settings did, and showed its tabs in the sidebar, which the
        // settings now say once.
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
        engine.create_tab(tab, self.window_id, text, size, scale_factor, activate);

        let mut new_tab = Tab::new(tab);
        new_tab.pinned = options.pinned;
        let pinned_count = self.pinned_count();
        let index = match options.after.and_then(|after| self.tab_index(after)) {
            Some(index) => index + 1,
            None if options.pinned => pinned_count,
            None => self.tabs.len(),
        };
        // The pinned tabs stay first.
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

        // A new tab is for typing where to go, unless it was opened somewhere already.
        if text.is_empty() {
            self.focus_location_bar(window, cx);
        } else {
            window.focus(&self.page_focus, cx);
        }
        Some(tab)
    }

    fn activate_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab == Some(tab) {
            return;
        }
        // The panel of a site's settings, and a screenshot, are of the tab that was active.
        self.close_site_settings(cx);
        self.close_screenshot(window, cx);
        let Some(engine) = self.engine.clone() else {
            return;
        };
        // A tab outside the split ends it.
        if self
            .split
            .as_ref()
            .is_some_and(|split| !split.contains(tab))
        {
            self.close_split(window, cx);
            if self.active_tab == Some(tab) {
                return;
            }
        }

        self.close_page_popup(cx);
        self.close_find_bar(window, cx);
        self.end_composition();
        self.hovered_tab = None;
        let main_pane_tab = self.main_pane_tab();
        if let Some(previous) = self.active_tab.take() {
            // The tab's preview shows what it showed last.
            engine.request_preview(previous);
            self.previous_active_tabs.retain(|other| *other != previous);
            self.previous_active_tabs.push(previous);
            // The two tabs of a split both stay shown.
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
        // The main page view shows the left tab of a split, whichever of the two is active.
        if self.main_pane_tab() != main_pane_tab || main_pane_tab.is_none() {
            let cursor = self
                .tabs
                .iter()
                .find(|other| Some(other.id) == self.main_pane_tab())
                .map(|tab| tab.cursor);
            if let Some(page_view) = &self.page_view {
                page_view.set_tab(self.main_pane_tab());
                page_view.set_cursor(cursor.unwrap_or_default());
            }
            self.page_state.borrow_mut().forget_reported_size();
        }
        if self.active_pane_focus(cx).is_focused(window) {
            engine.set_tab_focused(tab, true);
        }
        self.permission_prompt_shown(tab);

        let url = self
            .active_tab()
            .map(|tab| tab.url.clone())
            .unwrap_or_default();
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_url(&url, window, cx)
        });
        self.sync_location_bar(cx);
        if self.active_tab_shows_new_tab_page() {
            self.new_tab_page_shown(window, cx);
        }
        cx.notify();
    }

    fn close_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        self.remember_closed_tab(tab, cx);
        if let Some(engine) = &self.engine {
            engine.close_tab(tab);
        }
        // The engine confirms with TabClosed, which finds the tab gone already.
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
        // A split ends with either of its tabs. The other one stays shown if it was the active one.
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
            if let Some(pane) = &self.split_pane {
                pane.view.set_tab(None);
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
            // The tab below the closed one takes its place, or the one above it at the end of the list.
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
                    self.location_bar
                        .update(cx, |location_bar, cx| location_bar.set_url("", window, cx))
                }
            }
        }
        // A window whose last tab went closes, unless it is the only one.
        if self.tabs.is_empty() && Hub::global(cx).window_count() > 1 {
            window.remove_window();
        }
        cx.notify();
    }

    /// Gives the keyboard to the active tab: to the dialog its page asked for, if any, or to the page.
    pub(super) fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_page_dialog(window, cx) {
            let focus = self.active_pane_focus(cx);
            window.focus(&focus, cx);
        }
    }

    fn focus_location_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Carries out an edit from the Edit menu in the page, or in the field that has the keyboard.
    fn edit(&mut self, command: EditCommand, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_focus.is_focused(window) {
            self.with_active_tab(|engine, tab| engine.edit(tab, command));
            return;
        }
        // NB: gpui-component's `has_focused_input` needs its root view, which this window has none of.
        crate::location_bar::edit_focused_input(command, window, cx);
    }

    fn cycle_tabs(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.active_tab.and_then(|tab| self.tab_index(tab)) else {
            return;
        };
        let count = self.tabs.len() as isize;
        let next = (index as isize + offset).rem_euclid(count) as usize;
        let next = self.tabs[next].id;
        self.activate_tab(next, window, cx);
    }

    fn handle_page_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The keys of the fields over the page, as the find bar's, are theirs. An input method that composes text has
        // the keys until it settles.
        if !self.active_pane_focus(cx).is_focused(window) || self.is_composing() {
            return;
        }
        let keystroke = &event.keystroke;
        // A key that types text types it in the page itself. The input method gets the others, as dead keys, which
        // type nothing until the next key.
        let dead_key = keystroke
            .key_char
            .as_deref()
            .is_some_and(text_input::is_dead_key_text);
        if !dead_key
            && keystroke
                .key_char
                .as_deref()
                .is_some_and(|text| !text.is_empty())
        {
            cx.stop_propagation();
        }
        let text = keystroke.key_char.as_deref().filter(|_| !dead_key);
        if self.tooltip.is_some() || self.validation_message.is_some() {
            self.dismiss_page_bubbles();
            cx.notify();
        }
        self.with_active_tab(|engine, tab| {
            engine.key_event(
                tab,
                KeyEventKind::Down,
                &keystroke.key,
                text,
                modifier_bits(&keystroke.modifiers),
                event.is_held,
            )
        });
    }

    fn handle_page_key_up(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active_pane_focus(cx).is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        self.with_active_tab(|engine, tab| {
            engine.key_event(
                tab,
                KeyEventKind::Up,
                &keystroke.key,
                None,
                modifier_bits(&keystroke.modifiers),
                false,
            )
        });
    }

    /// The buttons at the start of the toolbar: the sidebar's, if there is a sidebar, and the ones that navigate.
    fn render_nav_buttons(
        &self,
        theme: Theme,
        sidebar_button: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let tab = self.active_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let is_loading = tab.is_some_and(|tab| tab.is_loading);
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .when(sidebar_button, |this| {
                this.child(
                    toolbar_button("toggle-sidebar", IconName::PanelLeft, true, theme).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.toggle_sidebar(&ToggleSidebar, window, cx)
                        }),
                    ),
                )
            })
            .child(
                toolbar_button("back", IconName::ArrowLeft, can_go_back, theme)
                    .on_click(cx.listener(|this, _, window, cx| this.go_back(&GoBack, window, cx))),
            )
            .child(
                toolbar_button("forward", IconName::ArrowRight, can_go_forward, theme).on_click(
                    cx.listener(|this, _, window, cx| this.go_forward(&GoForward, window, cx)),
                ),
            )
            .child(
                toolbar_button(
                    "reload",
                    if is_loading {
                        IconName::X
                    } else {
                        IconName::RotateCw
                    },
                    tab.is_some(),
                    theme,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if is_loading {
                        this.stop(&Stop, window, cx);
                    } else {
                        this.reload(&Reload, window, cx);
                    }
                })),
            )
    }

    /// The toolbar across the top of the window, which starts after the traffic lights unless a tab strip is above it.
    fn render_toolbar(
        &self,
        theme: Theme,
        under_tab_strip: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("toolbar")
            .h(px(TOOLBAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .pr_2()
            .when(under_tab_strip, |this| this.pl_2())
            .bg(theme.chrome)
            .border_b_1()
            .border_color(theme.border)
            // The toolbar stands in for the title bar, so it moves the window, as a title bar would.
            .on_mouse_down(MouseButton::Left, move_window)
            // The location bar stays where it is whether the sidebar shows the list or the rail.
            .child(
                self.render_nav_buttons(theme, !under_tab_strip, cx)
                    .when(!under_tab_strip, |this| this.pl(px(TRAFFIC_LIGHTS_WIDTH))),
            )
            // The gaps either side of the location bar are left empty, for moving the window.
            .child(div().flex_none().w(px(TOOLBAR_DRAG_GAP)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(MAX_LOCATION_BAR_WIDTH))
                    .flex()
                    .child(self.location_bar.clone()),
            )
            .child(div().flex_none().w(px(TOOLBAR_DRAG_GAP)))
            .child(
                div()
                    .ml_auto()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(self.render_extension_buttons(theme, cx)),
            )
    }

    /// The buttons at the end of the toolbar: the extensions', the downloads' and the browser menu's.
    fn render_extension_buttons(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // NB: Extensions do not run in private windows.
        let mut buttons = match self.privacy {
            Privacy::Normal => self.render_extension_toolbar_buttons(theme, cx),
            Privacy::Private => Vec::new(),
        };
        if !self.downloads.read(cx).is_empty() {
            buttons.push(self.render_downloads_button(theme, cx));
        }
        buttons.push(self.render_screenshot_button(theme, cx));
        buttons.extend(self.render_app_menu_button(theme, cx));
        buttons
    }

    /// The button that shows the downloads, with the progress of those that run.
    fn render_downloads_button(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let progress = self.downloads.read(cx).active_progress();
        toolbar_button("downloads", IconName::Download, true, theme)
            .relative()
            .when(progress.is_some(), |this| this.text_color(theme.accent))
            .when_some(progress.flatten(), |this, progress| {
                this.child(
                    div()
                        .absolute()
                        .left(px(6.))
                        .bottom(px(3.))
                        .w(px(16.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(theme.border)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(progress))
                                .rounded_full()
                                .bg(theme.accent),
                        ),
                )
            })
            .on_click(
                cx.listener(|this, _, window, cx| this.show_downloads(&ShowDownloads, window, cx)),
            )
            .into_any_element()
    }

    /// Brings the downloads window to the front, opening it if it is not open.
    fn show_downloads(&mut self, _: &ShowDownloads, _: &mut Window, cx: &mut Context<Self>) {
        cx.defer(Hub::show_downloads);
    }

    /// The page, with the bookmarks bar over it, which spans the page rather than the window, as in Ladybird's own UI.
    fn render_page_column(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_bookmarks_bar = !self.toolbar_in_sidebar();
        let floats = self.appearance_settings.show_bookmarks_bar == ShowBookmarksBar::OnHover;
        div()
            .id("page-column")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            // A bar that shows on hover floats over the page, rather than pushing it down.
            .when(shows_bookmarks_bar && !floats, |this| {
                this.children(self.render_bookmarks_bar(theme, cx))
            })
            .child(self.render_page_area(theme, cx))
            .when(shows_bookmarks_bar, |this| {
                this.children(self.render_hovered_bookmarks_bar(theme, cx))
            })
    }

    fn render_page_area(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        // The page view tracks the page's focus itself where it is shown, and the page area does everywhere else.
        let mut shows_page_view = false;
        let content: AnyElement = match (&self.engine_state, &self.engine, self.active_tab()) {
            (EngineState::Running, Some(_), Some(_)) if self.split.is_some() => {
                shows_page_view = true;
                div()
                    .size_full()
                    .relative()
                    .children(self.render_split(theme, cx))
                    .children(self.render_swipe_indicator(theme))
                    .children(self.render_page_dialog(theme, cx))
                    .children(self.render_notice(theme, cx))
                    .into_any_element()
            }
            (EngineState::Running, Some(_), Some(tab))
                if new_tab_page::is_new_tab_page(&tab.url) =>
            {
                div()
                    .size_full()
                    .relative()
                    .child(self.render_new_tab_page(theme, cx))
                    .children(self.render_page_dialog(theme, cx))
                    .children(self.render_notice(theme, cx))
                    .into_any_element()
            }
            (EngineState::Running, Some(engine), Some(tab)) => {
                let page: AnyElement = match (&self.page_view, self.shows_remote_layer()) {
                    (Some(page_view), true) => {
                        shows_page_view = true;
                        div()
                            .size_full()
                            .relative()
                            .child(page_view.native_view())
                            .child(synchronized_page_size_tracker(
                                engine.clone(),
                                tab.id,
                                self.page_state.clone(),
                                self.resize_sync.clone(),
                            ))
                            .into_any_element()
                    }
                    _ => {
                        let frame = tab.frame.as_ref().map(|(image, scale_factor)| PageFrame {
                            image: image.clone(),
                            scale_factor: *scale_factor,
                        });
                        page(
                            engine.clone(),
                            tab.id,
                            frame,
                            tab.cursor,
                            self.page_state.clone(),
                            self.page_focus.clone(),
                        )
                        .into_any_element()
                    }
                };
                div()
                    .size_full()
                    .relative()
                    .child(page)
                    .children(self.render_find_markers(theme))
                    .children(self.render_split_drop_zone(theme, cx))
                    .children(self.render_find_bar(theme, cx))
                    .children(self.render_screenshot(tab.id, theme, cx))
                    .children(self.render_swipe_indicator(theme))
                    .children(self.render_page_dialog(theme, cx))
                    .children(self.render_notice(theme, cx))
                    .when_some(tab.hovered_link.clone(), |this, link| {
                        this.child(
                            div()
                                .absolute()
                                .left_0()
                                .bottom_0()
                                .max_w(px(600.))
                                .px_2()
                                .py_1()
                                .rounded_tr_md()
                                .bg(theme.status)
                                .border_t_1()
                                .border_r_1()
                                .border_color(theme.border)
                                .text_size(px(12.))
                                .text_color(theme.muted_text)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(link),
                        )
                    })
                    .into_any_element()
            }
            (EngineState::Running, _, None) => {
                message("No tabs are open. Press ⌘T to open one.", theme)
            }
            (EngineState::Starting, _, _) => message("Starting Ladybird…", theme),
            (EngineState::Failed(error), _, _) => {
                message(format!("Ladybird did not start: {error}"), theme)
            }
            (EngineState::Stopped, _, _) | (EngineState::Running, None, Some(_)) => {
                message("Ladybird stopped.", theme)
            }
        };

        div()
            .id("page-area")
            .debug_selector(|| "page-area".into())
            .relative()
            .flex_1()
            .min_h_0()
            .when(!shows_page_view, |this| this.track_focus(&self.page_focus))
            .key_context("Page")
            .on_key_down(cx.listener(Self::handle_page_key_down))
            .on_key_up(cx.listener(Self::handle_page_key_up))
            .child(content)
            .child({
                // The page takes the window's text input from the system's input methods while it has the keyboard.
                let browser = cx.entity();
                let focus = self.active_pane_focus(cx);
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus,
                            gpui::ElementInputHandler::new(bounds, browser.clone()),
                            cx,
                        )
                    },
                )
                .absolute()
                .size_full()
            })
    }

    fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab("", window, cx);
    }

    fn close_active_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_tab {
            // A pinned tab closes only once unpinned.
            Some(tab) if self.tab_is_pinned(tab) => {}
            Some(tab) => self.close_tab(tab, window, cx),
            None => window.remove_window(),
        }
    }

    fn focus_location(&mut self, _: &FocusLocation, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_location_bar(window, cx);
    }

    fn reload(&mut self, _: &Reload, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.reload(tab));
    }

    fn stop(&mut self, _: &Stop, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.stop(tab));
    }

    fn go_back(&mut self, _: &GoBack, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.go_back(tab));
    }

    fn go_forward(&mut self, _: &GoForward, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.go_forward(tab));
    }

    fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.zoom(tab, Zoom::In));
    }

    fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.zoom(tab, Zoom::Out));
    }

    fn reset_zoom(&mut self, _: &ResetZoom, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.zoom(tab, Zoom::Reset));
    }

    /// Shows the tab at this place in the list, counting from 0, or the last one.
    fn select_tab_at(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let tab = match index {
            Some(index) => self.tabs.get(index),
            None => self.tabs.last(),
        };
        if let Some(tab) = tab.map(|tab| tab.id) {
            self.activate_tab(tab, window, cx);
            self.focus_page(window, cx);
        }
    }

    fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tabs(1, window, cx);
    }

    fn previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tabs(-1, window, cx);
    }

    /// Switches the sidebar between the full list and the rail of icons.
    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_expanded = !self.sidebar_expanded;
        self.sidebar_toggles += 1;
        self.sidebar_peek = false;
        self.peek_task = None;
        self.save_ui_state(cx);
        cx.notify();
    }

    /// Saves what the browser remembers of its interface, once it has stopped changing for a moment, as while the user
    /// drags the sidebar's edge.
    pub(super) fn save_ui_state(&mut self, cx: &mut Context<Self>) {
        let state = {
            let mut ui_state = self.ui_state.borrow_mut();
            ui_state.sidebar_width = Some(self.sidebar_width);
            ui_state.sidebar_collapsed = !self.sidebar_expanded;
            ui_state.clone()
        };
        self.save_ui_state = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            // The settings keep the sidebar's state too, and tell the browser back.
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

    fn toggle_bookmarks_bar(
        &mut self,
        _: &ToggleBookmarksBar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let show = if self.appearance_settings.show_bookmarks_bar == ShowBookmarksBar::Never {
            ShowBookmarksBar::Always
        } else {
            ShowBookmarksBar::Never
        };
        self.set_show_bookmarks_bar(show);
        cx.notify();
    }

    fn open_ladybird_website(
        &mut self,
        _: &OpenLadybirdWebsite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab("https://ladybird.org", window, cx);
    }

    /// Shows the settings in a tab, switching to the tab that has them open already.
    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.show_browser_page("about:settings", window, cx);
    }

    /// Opens the source of the active tab's page in a new tab.
    fn view_source(&mut self, _: &ViewSource, _: &mut Window, _: &mut Context<Self>) {
        self.with_active_tab(|engine, tab| engine.view_source(tab));
    }

    fn open_devtools(&mut self, _: &OpenDevTools, _: &mut Window, _: &mut Context<Self>) {
        if let Some(engine) = &self.engine {
            engine.open_devtools();
        }
    }

    fn close_devtools(&mut self, _: &CloseDevTools, _: &mut Window, _: &mut Context<Self>) {
        if let Some(engine) = &self.engine {
            engine.close_devtools();
        }
    }

    fn show_history(&mut self, _: &ShowHistory, window: &mut Window, cx: &mut Context<Self>) {
        self.show_browser_page("about:history", window, cx);
    }

    fn show_extensions(&mut self, _: &ShowExtensions, window: &mut Window, cx: &mut Context<Self>) {
        self.show_browser_page("about:extensions", window, cx);
    }

    /// Shows one of the browser's own pages, switching to the tab that has it open already.
    fn show_browser_page(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self
            .tabs
            .iter()
            .find(|tab| tab.url.starts_with(url))
            .map(|tab| tab.id);
        match existing {
            Some(tab) => {
                self.activate_tab(tab, window, cx);
                self.focus_page(window, cx);
            }
            None => self.open_tab(url, window, cx),
        }
    }

    /// Puts the native menus in step with the settings they show.
    fn update_menus(&self, cx: &mut Context<Self>) {
        let state = crate::MenuState {
            show_bookmarks_bar: self.appearance_settings.show_bookmarks_bar,
            devtools_running: Hub::global(cx).devtools_port().is_some(),
        };
        crate::set_menus(cx, &state);
    }

    pub(super) fn active_tab_is_new_tab_page(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| tab.url.is_empty() || tab.url == "about:newtab")
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;

        let title = self
            .active_tab()
            .map(|tab| tab.title.to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Zanybird".into());
        match self.privacy {
            Privacy::Normal => window.set_window_title(&title),
            Privacy::Private => window.set_window_title(&format!("{title} — Private Browsing")),
        }

        // NB: The window draws the system's blur behind it only while the new tab page shows through to it, since a
        // window that isn't opaque costs more to draw.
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
            .on_key_down(cx.listener(Self::handle_popup_typeahead))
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
            .on_action(cx.listener(Self::open_ladybird_website))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::view_source))
            .on_action(cx.listener(Self::open_devtools))
            .on_action(cx.listener(Self::close_devtools))
            .on_action(cx.listener(Self::show_history))
            .on_action(cx.listener(Self::show_extensions))
            .on_action(cx.listener(Self::toggle_theme_picker))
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
                    // The pointer that leaves the floating bookmarks bar for the sidebar takes it away.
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
                    .child(self.render_page_column(theme, cx))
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

/// Ladybird's icon for extensions, as its about:extensions page has for a favicon, so that the toolbar's button looks
/// like the page it leads to. GPUI tints it as it does Lucide's icons.
pub(super) const EXTENSIONS_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 4.5h3a1.5 1.5 0 1 1 3 0h3v3a1.5 1.5 0 1 1 0 3v3h-9z"/></svg>"#;

fn toolbar_button(
    id: &'static str,
    icon: impl Into<Icon>,
    enabled: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || format!("{id}-button"))
        .size(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .occlude()
        .when(enabled, |this| {
            this.text_color(theme.text)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover))
        })
        .when(!enabled, |this| {
            this.text_color(theme.muted_text).opacity(0.5)
        })
        .child(Icon::new(icon).size(px(16.)))
}

/// Moves the window from a press on empty space of its own, as a title bar does, or zooms it on a double click.
fn move_window(event: &gpui::MouseDownEvent, window: &mut Window, _: &mut gpui::App) {
    if event.click_count == 2 {
        window.titlebar_double_click();
    } else {
        window.start_window_move();
    }
}

fn window_is_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

/// Whether a page can be bookmarked: not the new tab page, nor a tab with nothing in it yet.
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

fn render_image(frame: Frame) -> Option<Arc<RenderImage>> {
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
