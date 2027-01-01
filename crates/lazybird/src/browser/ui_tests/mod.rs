//! These tests do not read or write the profile. `Hub::init_for_test` makes sure of this.

#[cfg(not(target_os = "windows"))]
mod accessibility;
#[cfg(target_os = "windows")]
mod accessibility_windows;
mod bookmarks_bar;
mod bookmarks_page;
mod bubbles;
mod clipboard;
mod closing;
mod crash_screen;
mod display_sharing;
mod downloads;
mod engine_state;
mod extension_prompts;
mod extension_sidebar;
mod extension_windows;
mod extensions;
mod fields;
mod file_drop;
mod find_bar;
mod history_menu;
mod hovered_link;
mod input_method;
mod location_bar;
mod look_up;
mod menus;
mod new_tab_page;
mod other_devices;
mod page_background;
mod page_controls;
mod picture_in_picture;
mod pointer_lock;
mod prompts;
mod reader_view;
mod screenshot;
mod session_restore;
mod sidebar;
mod site_settings;
mod split;
mod swipe;
mod sync;
mod tab_drag;
mod tab_groups;
mod tab_strip;
mod tab_view;
mod tabs;
mod theme_browser;
mod unloading;
mod updates;
mod welcome;
mod window_controls;

use std::{sync::Arc, time::Duration};

use gpui::{
    App, Bounds, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext, WindowHandle,
};

use super::{Browser, Privacy, WindowContents, page_popups::Entry};
use crate::{
    engine::{Command, Engine, EngineEvent, Frame, PageAddress, Recorder, TabId, TabSettings},
    hub::Hub,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileDragEnd {
    Drop,
    /// The pointer leaves the window, or the user cancels the drag.
    Exit,
}

pub(super) struct BrowserTest {
    cx: VisualTestContext,
    window: WindowHandle<Browser>,
    recorder: Arc<Recorder>,
}

impl BrowserTest {
    /// The engine is ready, and each tab has loaded its page. The last tab is active.
    pub fn new(cx: &mut TestAppContext, urls: &[&str]) -> Self {
        Self::new_with_privacy(cx, urls, Privacy::Normal)
    }

    pub fn new_with_privacy(cx: &mut TestAppContext, urls: &[&str], privacy: Privacy) -> Self {
        let urls: Vec<String> = urls.iter().map(|url| url.to_string()).collect();
        let mut test = Self::starting(cx, WindowContents::Urls(urls), privacy, |_| {});
        test.send(EngineEvent::Ready(Ok(())));
        test.load_new_tabs();
        // The window makes the first tab active, but the tests expect the last tab to be active.
        if let Some(last) = test.tabs().last().copied() {
            test.update(|browser, window, cx| browser.activate_tab(last, window, cx));
        }
        test.commands();
        test
    }

    /// The window waits for the engine, which is not ready yet. `prepare` runs before the window opens.
    pub fn starting(
        cx: &mut TestAppContext,
        contents: WindowContents,
        privacy: Privacy,
        prepare: impl FnOnce(&mut App),
    ) -> Self {
        let (engine, recorder) = Engine::recording();
        cx.update(|cx| {
            crate::init_app(cx);
            Hub::init_for_test(engine, cx);
            prepare(cx);
            Hub::open_window_with_privacy(contents, privacy, cx);
        });
        cx.run_until_parked_with_frame();
        let window = cx
            .update(|cx| Hub::global(cx).handles().first().copied())
            .expect("the browser window opened");
        Self {
            cx: VisualTestContext::from_window(window.into(), cx),
            window,
            recorder,
        }
    }

    /// The real engine sends these events when it loads a page. The recording engine does not. So the test sends them
    /// for each tab that the window opened since the last call of `commands`.
    fn load_new_tabs(&mut self) {
        let tabs: Vec<(TabId, String)> = self
            .commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::CreateTab { tab, text, .. } => Some((tab, text)),
                _ => None,
            })
            .collect();
        for (tab, url) in tabs {
            let url = if url.is_empty() { "about:newtab" } else { &url };
            self.load(tab, url, "Page");
        }
    }

    /// The engine presents a white frame of the page at this size, in device pixels.
    pub fn frame(&mut self, tab: TabId, width: u32, height: u32) {
        self.recorder.put_frame(
            tab,
            Frame {
                width,
                height,
                device_pixel_ratio: 1.,
                bgra: vec![0xff; (width * height * 4) as usize],
            },
        );
        self.send(EngineEvent::FrameReady(tab));
    }

    /// Whether the window keeps a frame of the tab's page to show.
    pub fn has_frame(&mut self, tab: TabId) -> bool {
        self.read(|browser, _| {
            browser
                .tabs
                .iter()
                .any(|shown| shown.id == tab && shown.frame.is_some())
        })
    }

    pub fn load(&mut self, tab: TabId, url: &str, title: &str) {
        self.change_url(tab, url);
        self.send(EngineEvent::TitleChanged(tab, title.into()));
        self.send(EngineEvent::LoadingChanged(tab, false));
    }

    /// The engine reports the URL, with texts that are the URL itself.
    pub fn change_url(&mut self, tab: TabId, url: &str) {
        self.send(EngineEvent::UrlChanged {
            tab,
            url: url.into(),
            address: PageAddress {
                address_text: url.into(),
                display_text: url.into(),
                ..Default::default()
            },
        });
    }

    /// Another application asks the browser to open the URLs, as macOS does for the default browser.
    pub fn open_urls(&mut self, urls: &[&str]) {
        let urls = urls.iter().map(|url| url.to_string()).collect();
        self.cx.cx.update(|cx| Hub::open_urls(urls, cx));
        self.cx.run_until_parked_with_frame();
    }

    pub fn send(&mut self, event: EngineEvent) {
        self.cx.cx.update(|cx| Hub::dispatch(event, cx));
        self.cx.run_until_parked_with_frame();
    }

    /// Takes the commands that the window gave the engine since the last call. So each call returns only newer
    /// commands.
    pub fn set_unload_check(&self, tab: TabId, check: crate::engine::UnloadCheck) {
        self.recorder.set_unload_check(tab, check);
    }

    pub fn set_asks_before_closing(&self, tab: TabId) {
        self.recorder.set_asks_before_closing(tab);
    }

    /// Whether the page of the tab is as it was when it let the user leave, which it is without this call.
    pub fn set_still_agrees_to_close(&self, tab: TabId, agrees: bool) {
        self.recorder.set_still_agrees_to_close(tab, agrees);
    }

    /// The user presses the close button of the window.
    pub fn press_close_button(&mut self) {
        if self.cx.simulate_close() {
            self.update(|_, window, _| window.remove_window());
        }
        self.cx.run_until_parked_with_frame();
    }

    /// How often a press on the window's chrome started to move the window.
    pub fn window_moves(&self) -> usize {
        self.cx.platform_window().window_move_count()
    }

    pub fn commands(&self) -> Vec<Command> {
        self.recorder.take()
    }

    /// A screen reader starts to read the window.
    pub fn start_screen_reader(&mut self) {
        if !cfg!(target_os = "windows") {
            self.update(|browser, _, _| browser.pages_are_read = || true);
        }
        self.activate_accessibility();
    }

    /// A program that isn't a screen reader, such as a window manager, turns on the window's accessibility.
    #[cfg(not(target_os = "windows"))]
    pub fn start_window_manager(&mut self) {
        self.update(|browser, _, _| browser.pages_are_read = || false);
        self.activate_accessibility();
    }

    fn activate_accessibility(&mut self) {
        self.cx.simulate_accessibility_activation();
        self.cx.run_until_parked_with_frame();
    }

    /// The accessibility tree that the window gave the screen reader last.
    pub fn accessibility_tree(&mut self) -> gpui::accesskit::TreeUpdate {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked_with_frame();
        self.cx
            .update(|window, _| window.last_a11y_tree_update().cloned())
            .expect("the window gave a screen reader its tree")
    }

    pub fn read<R>(&mut self, f: impl FnOnce(&Browser, &App) -> R) -> R {
        let window = self.window;
        self.cx
            .cx
            .read(|cx| f(window.read(cx).expect("the window is open"), cx))
    }

    pub fn update<R>(
        &mut self,
        f: impl FnOnce(&mut Browser, &mut gpui::Window, &mut gpui::Context<Browser>) -> R,
    ) -> R {
        let result = self
            .window
            .update(&mut self.cx.cx, f)
            .expect("the window is open");
        self.cx.run_until_parked_with_frame();
        result
    }

    pub fn tabs(&mut self) -> Vec<TabId> {
        self.read(|browser, _| browser.tabs.iter().map(|tab| tab.id).collect())
    }

    pub fn active_tab(&mut self) -> TabId {
        self.read(|browser, _| browser.active_tab)
            .expect("a tab is active")
    }

    /// Returns `None` when the window draws no element with the debug selector.
    pub fn find(&mut self, selector: &str) -> Option<Bounds<Pixels>> {
        // GPUI needs a static string for the selector. A test asks for few selectors, so the leak is small.
        let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked_with_frame();
        self.cx.debug_bounds(selector)
    }

    /// Unlike `find`, this draws no new frame. So it sees what the user saw after the last input.
    pub fn find_as_drawn(&mut self, selector: &str) -> Option<Bounds<Pixels>> {
        let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
        self.cx.debug_bounds(selector)
    }

    /// The file the browser last asked the system to open in its default app.
    pub fn opened_file(&self) -> Option<std::path::PathBuf> {
        self.cx.platform().opened_path()
    }

    pub fn window_title(&self) -> Option<String> {
        self.cx.window_title()
    }

    pub fn shows(&mut self, selector: &str) -> bool {
        self.find(selector).is_some()
    }

    fn center_of(&mut self, selector: &str) -> gpui::Point<Pixels> {
        self.find(selector)
            .unwrap_or_else(|| panic!("nothing shows with the debug selector {selector:?}"))
            .center()
    }

    pub fn click(&mut self, selector: &str) {
        let position = self.center_of(selector);
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx.simulate_click(position, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    /// The key that opens a link in a new tab: Command on macOS, and Control elsewhere.
    pub fn secondary_key(&mut self) -> Modifiers {
        self.cx.update(|_, cx| Modifiers::secondary_key(cx))
    }

    /// A click with `button` while the user holds `modifiers`.
    pub fn click_with(&mut self, selector: &str, button: MouseButton, modifiers: Modifiers) {
        let position = self.center_of(selector);
        self.cx.simulate_mouse_move(position, None, modifiers);
        self.cx.simulate_mouse_down(position, button, modifiers);
        self.cx.simulate_mouse_up(position, button, modifiers);
        self.cx.run_until_parked_with_frame();
    }

    /// The addresses of the tabs opened since the last call, which drops the other commands.
    pub fn opened_tabs(&mut self) -> Vec<String> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::CreateTab { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    pub fn hover(&mut self, selector: &str) {
        let position = self.center_of(selector);
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    /// `fraction` is the part of the width from the left edge, from 0 to 1. The click is at the vertical middle.
    pub fn click_across(&mut self, selector: &str, fraction: f32) {
        let bounds = self
            .find(selector)
            .unwrap_or_else(|| panic!("nothing shows with the debug selector {selector:?}"));
        let position = gpui::point(
            bounds.origin.x + bounds.size.width * fraction,
            bounds.center().y,
        );
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx.simulate_click(position, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    /// The user resizes the window, as the platform reports it.
    pub fn resize(&mut self, size: gpui::Size<Pixels>) {
        self.cx.simulate_resize(size);
        self.cx.run_until_parked_with_frame();
    }

    pub fn drag(&mut self, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
        self.start_drag(from, to);
        self.end_drag(to);
    }

    /// Presses at `from` and moves to `to`, without a release.
    pub fn start_drag(&mut self, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
        self.cx.simulate_mouse_move(from, None, Modifiers::none());
        self.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked_with_frame();
        // A real drag first moves less than GPUI's drag threshold. That move can render the window again before the
        // drag starts.
        self.cx.simulate_mouse_move(
            from + gpui::point(gpui::px(1.), gpui::px(0.)),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        self.cx.run_until_parked_with_frame();
        self.continue_drag(from, to);
    }

    pub fn continue_drag(&mut self, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
        for step in 1..=4 {
            let position = from + (to - from) * (step as f32 / 4.);
            self.cx
                .simulate_mouse_move(position, Some(MouseButton::Left), Modifiers::none());
            self.cx.run_until_parked_with_frame();
        }
    }

    pub fn end_drag(&mut self, to: gpui::Point<Pixels>) {
        self.cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    /// The user drags files from another application into the window, through each point in turn. `end` says how the drag
    /// ends at the last point.
    pub fn drag_files(
        &mut self,
        paths: &[&str],
        through: &[gpui::Point<Pixels>],
        end: FileDragEnd,
    ) {
        let (first, rest) = through
            .split_first()
            .expect("the drag goes through a point");
        self.cx.simulate_event(gpui::FileDropEvent::Entered {
            position: *first,
            paths: gpui::ExternalPaths(paths.iter().map(std::path::PathBuf::from).collect()),
        });
        self.cx.run_until_parked_with_frame();
        for position in rest {
            self.cx.simulate_event(gpui::FileDropEvent::Pending {
                position: *position,
            });
            self.cx.run_until_parked_with_frame();
        }
        if end == FileDragEnd::Drop {
            let position = *through.last().unwrap_or(first);
            self.cx
                .simulate_event(gpui::FileDropEvent::Submit { position });
            self.cx.run_until_parked_with_frame();
        }
        // The system ends each drag with an exit, also after a drop.
        self.cx.simulate_event(gpui::FileDropEvent::Exited);
        self.cx.run_until_parked_with_frame();
    }

    pub fn scale_factor(&mut self) -> f32 {
        self.cx.update(|window, _| window.scale_factor())
    }

    pub fn right_click(&mut self, selector: &str) {
        let position = self.center_of(selector);
        self.right_click_at(position);
    }

    pub fn right_click_at(&mut self, position: gpui::Point<Pixels>) {
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx
            .simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    /// The user scrolls a touchpad over the point, in pixels. A positive `delta_y` moves the content down.
    pub fn scroll(&mut self, position: gpui::Point<Pixels>, delta_y: f32) {
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(delta_y))),
            ..Default::default()
        });
        self.cx.run_until_parked_with_frame();
    }

    /// `keystrokes` uses the keystroke format of GPUI, for example `secondary-alt-u escape`.
    pub fn keys(&mut self, keystrokes: &str) {
        self.cx.simulate_keystrokes(keystrokes);
        self.cx.run_until_parked_with_frame();
    }

    /// The user switches to another application or window.
    pub fn deactivate_window(&mut self) {
        self.cx.deactivate_window();
        self.cx.run_until_parked_with_frame();
    }

    /// The user changes the settings of the tabs, in a profile that has its defaults.
    pub fn change_tab_settings(&mut self, change: impl FnOnce(&mut TabSettings)) {
        let mut settings = self.read(|browser, _| {
            browser.ui_state.borrow_mut().tab_defaults_applied = true;
            browser.tab_settings
        });
        change(&mut settings);
        self.send(EngineEvent::TabSettings(settings));
    }

    /// The user switches back to the window.
    pub fn activate_window(&mut self) {
        self.update(|_, window, _| window.activate_window());
    }

    /// The user answers the open dialog of the system. `None` cancels it.
    pub fn choose_files(&mut self, paths: Option<&[&str]>) {
        self.cx.platform().simulate_path_prompt_response(|_| {
            paths.map(|paths| paths.iter().map(std::path::PathBuf::from).collect())
        });
        self.cx.run_until_parked_with_frame();
    }

    /// The user answers the save dialog of the system. `None` cancels it.
    pub fn choose_save_path(&mut self, path: Option<&std::path::Path>) {
        self.cx
            .platform()
            .simulate_new_path_selection(|_| path.map(std::path::Path::to_path_buf));
        self.cx.run_until_parked_with_frame();
    }

    /// What the browser tells the user in the corner of the window.
    pub fn notice(&mut self) -> Option<String> {
        self.read(|browser, _| browser.notice_message().map(str::to_owned))
    }

    /// The user copies the text in another application.
    pub fn copy_text(&mut self, text: &str) {
        let item = gpui::ClipboardItem::new_string(text.to_owned());
        self.cx
            .update(|_, cx| cx.write_clipboard(gpui::ClipboardKind::Standard, item));
    }

    pub fn copied_text(&mut self) -> Option<String> {
        self.cx.update(|_, cx| super::copied_text(cx))
    }

    pub fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked_with_frame();
    }

    /// Advances the test clock, so timers fire. No real time passes.
    pub fn wait(&mut self, duration: Duration) {
        self.cx.advance_clock(duration);
        self.cx.run_until_parked_with_frame();
    }

    /// The `bool` is whether the user can pick the item. An item of a submenu has the name of the submenu in front, for
    /// example "Developer > View Page Source".
    pub fn menu_items(&mut self) -> Vec<(String, bool)> {
        fn collect(entries: &[Entry], prefix: &str, items: &mut Vec<(String, bool)>) {
            for entry in entries {
                match entry {
                    Entry::Item { label, enabled, .. } => {
                        items.push((format!("{prefix}{label}"), *enabled))
                    }
                    Entry::Submenu { label, entries, .. } => {
                        collect(entries, &format!("{prefix}{label} > "), items)
                    }
                    Entry::Label(_) | Entry::Custom(_) | Entry::Separator => {}
                }
            }
        }
        self.read(|browser, _| {
            let mut items = Vec::new();
            if let Some(popup) = &browser.page_popup {
                collect(&popup.entries(), "", &mut items);
            }
            items
        })
    }

    pub fn menu_labels(&mut self) -> Vec<String> {
        self.menu_items()
            .into_iter()
            .map(|(label, _)| label)
            .collect()
    }

    /// `path` has the same form as in [`Self::menu_items`]. This closes the menu before it runs the item, as a click
    /// does.
    pub fn choose_menu_item(&mut self, path: &str) {
        fn find(entries: &[Entry], prefix: &str, path: &str) -> Option<Entry> {
            entries.iter().find_map(|entry| match entry {
                Entry::Item { label, .. } if format!("{prefix}{label}") == path => {
                    Some(entry.clone())
                }
                Entry::Submenu { label, entries, .. } => {
                    find(entries, &format!("{prefix}{label} > "), path)
                }
                _ => None,
            })
        }
        let entry = self.read(|browser, _| {
            browser
                .page_popup
                .as_ref()
                .and_then(|popup| find(&popup.entries(), "", path))
        });
        let Some(Entry::Item {
            enabled, on_click, ..
        }) = entry
        else {
            panic!(
                "the open menu has no item {path:?}: {:?}",
                self.menu_labels()
            );
        };
        assert!(enabled, "the menu item {path:?} can't be picked");
        self.update(|browser, _, cx| browser.close_page_popup(cx));
        self.cx.update(|window, cx| on_click(window, cx));
        self.cx.run_until_parked_with_frame();
    }
}
