//! The browser window: a toolbar across the top, the bookmarks bar under it, the tabs in a sidebar on the left, and the
//! active tab's page.

mod bookmarks_bar;
mod page_popups;
mod sidebar;

use std::{cell::RefCell, num::NonZeroU32, rc::Rc, sync::Arc, time::Duration};

use futures::StreamExt as _;
use gpui::{
    AnyElement, Context, CursorStyle, Entity, FocusHandle, Focusable as _, ImageFrame,
    KeyDownEvent, KeyUpEvent, MouseButton, RenderImage, SharedString, Subscription, Task, Window,
    actions, div, prelude::*, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::{
    bookmarks::Bookmarks,
    engine::{
        DeviceSize, EditCommand, Engine, EngineEvent, Frame, KeyEventKind, TabId, Zoom,
        profile_directory,
    },
    location_bar::{BookmarkState, LocationBar, LocationBarEvent},
    page::{PageFrame, PageState, modifier_bits, page, page_size_tracker},
    page_view::PageView,
    tab_groups::{GroupId, TabGroup},
    text_field::TextField,
    theme::Theme,
    ui_state::UiState,
};

actions!(
    zedbird,
    [
        NewTab,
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
const MAX_LOCATION_BAR_WIDTH: f32 = 860.;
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
    cursor: CursorStyle,
    hovered_link: Option<SharedString>,
    group: Option<GroupId>,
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
            cursor: CursorStyle::Arrow,
            hovered_link: None,
            group: None,
        }
    }
}

enum EngineState {
    Starting,
    Running,
    Failed(SharedString),
    Stopped,
}

pub struct Browser {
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
    bookmarks: Bookmarks,
    bookmarks_bar_open: bool,
    location_bar: Entity<LocationBar>,
    theme: Theme,
    /// The native view that shows the active tab's page from the Compositor's remote layer.
    page_view: Option<PageView>,
    /// The CoreAnimation context the page view shows, if any. Without one, the page area paints copies of the frames.
    remote_layer: Option<NonZeroU32>,
    /// Focused while keys go to the page. It belongs to the page view when there is one.
    page_focus: FocusHandle,
    /// A context menu, or the options of a `<select>`, over the page.
    page_popup: Option<page_popups::PagePopup>,
    notice: Option<page_popups::Notice>,
    page_state: Rc<RefCell<PageState>>,
    ui_state: UiState,
    save_ui_state: Option<Task<()>>,
    /// What to open once the engine is ready.
    startup_urls: Vec<String>,
    _engine_events: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// The popover that names, colors, ungroups or closes a tab group.
struct GroupEditor {
    group: GroupId,
    /// Where the editor's top left corner is, in the window.
    position: gpui::Point<gpui::Pixels>,
    name_field: Entity<TextField>,
    _subscription: Subscription,
}

impl Browser {
    pub fn new(startup_urls: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let location_bar = cx.new(|cx| LocationBar::new(window, cx));

        let (engine, engine_state, engine_events) = match Engine::start(cx) {
            Ok((engine, mut events)) => {
                let task = cx.spawn_in(window, async move |this, cx| {
                    while let Some(event) = events.next().await {
                        let handled = this.update_in(cx, |this, window, cx| {
                            this.handle_engine_event(event, window, cx)
                        });
                        if handled.is_err() {
                            break;
                        }
                    }
                });
                (Some(engine), EngineState::Starting, Some(task))
            }
            Err(error) => (None, EngineState::Failed(format!("{error:#}").into()), None),
        };

        let page_view = engine.clone().and_then(|engine| {
            PageView::new(engine, window, cx)
                .inspect_err(|error| log::error!("Unable to create the page view: {error:#}"))
                .ok()
        });
        let page_focus = match &page_view {
            Some(page_view) => page_view.focus_handle(cx),
            None => cx.focus_handle(),
        };

        let subscriptions = vec![
            cx.subscribe_in(&location_bar, window, Self::handle_location_bar_event),
            cx.on_focus(&page_focus, window, |this, _, _| {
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
        ];
        gpui_component::Theme::sync_system_appearance(Some(window), cx);
        let theme = Theme::for_appearance(window.appearance());
        location_bar.update(cx, |location_bar, cx| location_bar.set_theme(theme, cx));
        let ui_state = UiState::load();

        Self {
            engine,
            engine_state,
            tabs: Vec::new(),
            active_tab: None,
            groups: Vec::new(),
            next_group_id: 1,
            group_editor: None,
            sidebar_expanded: !ui_state.sidebar_collapsed,
            sidebar_width: ui_state
                .sidebar_width
                .unwrap_or(DEFAULT_SIDEBAR_WIDTH)
                .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH),
            sidebar_peek: false,
            peek_task: None,
            bookmarks: Bookmarks::load(
                profile_directory()
                    .ok()
                    .map(|directory| directory.join("zedbird-bookmarks.tsv")),
            ),
            bookmarks_bar_open: true,
            location_bar,
            theme,
            page_view,
            remote_layer: None,
            page_focus,
            page_popup: None,
            notice: None,
            page_state: Rc::default(),
            ui_state,
            save_ui_state: None,
            startup_urls,
            _engine_events: engine_events,
            _subscriptions: subscriptions,
        }
    }

    fn handle_engine_event(
        &mut self,
        event: EngineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, EngineEvent::FrameReady(_)) {
            log::debug!("{event:?}");
        }
        match event {
            EngineEvent::Ready(Ok(())) => {
                self.engine_state = EngineState::Running;
                let urls = std::mem::take(&mut self.startup_urls);
                if urls.is_empty() {
                    self.open_tab("", window, cx);
                } else {
                    for url in &urls {
                        self.open_tab(url, window, cx);
                    }
                }
            }
            EngineEvent::Ready(Err(error)) => {
                log::error!("The engine did not start: {error}");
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
            } => {
                let index = opener
                    .and_then(|opener| self.tab_index(opener))
                    .map_or(self.tabs.len(), |index| index + 1);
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
                let is_active = self.active_tab == Some(tab);
                if let Some(tab) = self.tab_mut(tab) {
                    tab.url = url.clone().into();
                }
                if is_active {
                    self.location_bar.update(cx, |location_bar, cx| {
                        location_bar.set_url(&url, window, cx)
                    });
                }
            }
            EngineEvent::LoadingChanged(tab, is_loading) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.is_loading = is_loading;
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
                if self.active_tab == Some(tab)
                    && let Some(page_view) = &self.page_view
                {
                    page_view.set_cursor(cursor);
                }
            }
            EngineEvent::RemoteLayerChanged(context_id) => {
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
        }
        self.sync_location_bar(cx);
        cx.notify();
    }

    fn appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        gpui_component::Theme::sync_system_appearance(Some(window), cx);
        self.theme = Theme::for_appearance(window.appearance());
        let theme = self.theme;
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
                window.focus(&self.page_focus, cx);
            }
            LocationBarEvent::Cancel => window.focus(&self.page_focus, cx),
            LocationBarEvent::ToggleBookmark => self.toggle_bookmark(&ToggleBookmark, window, cx),
        }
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
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if !matches!(self.engine_state, EngineState::Running) {
            return;
        }

        let (size, scale_factor) = self
            .page_state
            .borrow()
            .last_size()
            .unwrap_or((DEFAULT_PAGE_SIZE, window.scale_factor()));
        let tab = engine.allocate_tab_id();
        engine.create_tab(tab, text, size, scale_factor, true);
        self.tabs.push(Tab::new(tab));
        self.activate_tab(tab, window, cx);

        // A new tab is for typing where to go, unless it was opened somewhere already.
        if text.is_empty() {
            self.focus_location_bar(window, cx);
        } else {
            window.focus(&self.page_focus, cx);
        }
    }

    fn activate_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab == Some(tab) {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };

        self.close_page_popup(cx);
        if let Some(previous) = self.active_tab.take() {
            engine.set_tab_active(previous, false);
            let frame = self.tab_mut(previous).and_then(|tab| tab.frame.take());
            if let Some((image, _)) = frame {
                cx.drop_image(image, Some(window));
            }
        }

        self.active_tab = Some(tab);
        engine.set_tab_active(tab, true);
        let cursor = self.active_tab().map(|tab| tab.cursor);
        if let Some(page_view) = &self.page_view {
            page_view.set_tab(Some(tab));
            page_view.set_cursor(cursor.unwrap_or_default());
        }
        if self.page_focus.is_focused(window) {
            engine.set_tab_focused(tab, true);
        }
        self.page_state.borrow_mut().forget_reported_size();

        let url = self
            .active_tab()
            .map(|tab| tab.url.clone())
            .unwrap_or_default();
        self.location_bar.update(cx, |location_bar, cx| {
            location_bar.set_url(&url, window, cx)
        });
        self.sync_location_bar(cx);
        cx.notify();
    }

    fn close_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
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
        let removed = self.tabs.remove(index);
        self.prune_groups();
        for image in removed
            .frame
            .map(|(image, _)| image)
            .into_iter()
            .chain(removed.favicon)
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
        cx.notify();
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

    fn edit(&mut self, command: EditCommand, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.group_editor
            && editor.name_field.read(cx).is_focused(window)
        {
            editor.name_field.update(cx, |field, cx| match command {
                EditCommand::Cut => field.cut(cx),
                EditCommand::Copy => field.copy(cx),
                EditCommand::Paste => field.paste(cx),
                EditCommand::SelectAll => field.select_all(cx),
                EditCommand::Undo | EditCommand::Redo => {}
            });
            return;
        }
        if self.location_bar.read(cx).is_focused(window, cx) {
            self.location_bar.update(cx, |location_bar, cx| {
                location_bar.edit(command, window, cx)
            });
            return;
        }
        self.with_active_tab(|engine, tab| engine.edit(tab, command));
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
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        self.with_active_tab(|engine, tab| {
            engine.key_event(
                tab,
                KeyEventKind::Down,
                &keystroke.key,
                keystroke.key_char.as_deref(),
                modifier_bits(&keystroke.modifiers),
                event.is_held,
            )
        });
    }

    fn handle_page_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, _: &mut Context<Self>) {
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

    fn render_toolbar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.active_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let is_loading = tab.is_some_and(|tab| tab.is_loading);
        // The location bar starts where the page does, when the sidebar is wide enough to leave it room.
        let buttons_width = if self.sidebar_expanded {
            self.sidebar_width
        } else {
            0.
        };

        div()
            .id("toolbar")
            .h(px(TOOLBAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .pr_2()
            .bg(theme.chrome)
            .border_b_1()
            .border_color(theme.border)
            // The toolbar stands in for the title bar, so it moves the window, as a title bar would.
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            .child(
                div()
                    .flex_none()
                    .min_w(px(buttons_width))
                    .pl(px(TRAFFIC_LIGHTS_WIDTH))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        toolbar_button("toggle-sidebar", IconName::PanelLeft, true, theme)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_sidebar(&ToggleSidebar, window, cx)
                            })),
                    )
                    .child(
                        toolbar_button("back", IconName::ArrowLeft, can_go_back, theme).on_click(
                            cx.listener(|this, _, window, cx| this.go_back(&GoBack, window, cx)),
                        ),
                    )
                    .child(
                        toolbar_button("forward", IconName::ArrowRight, can_go_forward, theme)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.go_forward(&GoForward, window, cx)
                            })),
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
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if is_loading {
                                    this.stop(&Stop, window, cx);
                                } else {
                                    this.reload(&Reload, window, cx);
                                }
                            },
                        )),
                    ),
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

    fn render_extension_buttons(&self, _: Theme, _: &mut Context<Self>) -> Vec<AnyElement> {
        Vec::new()
    }

    fn render_page_area(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        // The page view tracks the page's focus itself where it is shown, and the page area does everywhere else.
        let mut shows_page_view = false;
        let content: AnyElement = match (&self.engine_state, &self.engine, self.active_tab()) {
            (EngineState::Running, Some(engine), Some(tab)) => {
                let page: AnyElement = match (&self.page_view, self.shows_remote_layer()) {
                    (Some(page_view), true) => {
                        shows_page_view = true;
                        div()
                            .size_full()
                            .relative()
                            .child(page_view.native_view())
                            .child(page_size_tracker(
                                engine.clone(),
                                tab.id,
                                self.page_state.clone(),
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
            .flex_1()
            .min_w_0()
            .h_full()
            .when(!shows_page_view, |this| this.track_focus(&self.page_focus))
            .key_context("Page")
            .on_key_down(cx.listener(Self::handle_page_key_down))
            .on_key_up(cx.listener(Self::handle_page_key_up))
            .child(content)
    }

    fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab("", window, cx);
    }

    fn close_active_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_tab {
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

    fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tabs(1, window, cx);
    }

    fn previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tabs(-1, window, cx);
    }

    /// Switches the sidebar between the full list and the rail of icons.
    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_expanded = !self.sidebar_expanded;
        self.sidebar_peek = false;
        self.peek_task = None;
        self.save_ui_state(cx);
        cx.notify();
    }

    /// Saves what the browser remembers of its interface, once it has stopped changing for a moment, as while the user
    /// drags the sidebar's edge.
    pub(super) fn save_ui_state(&mut self, cx: &mut Context<Self>) {
        self.ui_state.sidebar_width = Some(self.sidebar_width);
        self.ui_state.sidebar_collapsed = !self.sidebar_expanded;
        let state = self.ui_state.clone();
        self.save_ui_state = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            cx.background_spawn(async move { state.save() }).await;
        }));
    }

    fn toggle_bookmarks_bar(
        &mut self,
        _: &ToggleBookmarksBar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bookmarks_bar_open = !self.bookmarks_bar_open;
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
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;

        let title = self
            .active_tab()
            .map(|tab| tab.title.to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Zedbird".into());
        window.set_window_title(&title);

        div()
            .id("browser")
            .key_context("Browser")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.chrome)
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .on_action(cx.listener(Self::new_tab))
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
            .child(self.render_toolbar(theme, cx))
            .children(self.render_bookmarks_bar(theme, cx))
            .child(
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
                    .child(self.render_sidebar(theme, cx))
                    .child(self.render_page_area(theme, cx))
                    .children(self.render_sidebar_peek(theme, cx)),
            )
            .children(self.render_page_popup())
    }
}

fn toolbar_button(
    id: &'static str,
    icon: IconName,
    enabled: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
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
