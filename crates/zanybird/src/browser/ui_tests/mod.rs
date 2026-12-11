//! Tests of the browser window's interface, which drive it with input as the user would and with the events that the
//! engine sends, on GPUI's test platform. The engine is one that records the commands it is given, so a test checks
//! both what the window shows and what it asked the engine to do. Nothing is read from or saved to the profile.

mod bookmarks_bar;
mod bubbles;
mod extensions;
mod menus;
mod new_tab_page;
mod prompts;
mod screenshot;
mod site_settings;
mod tabs;

use std::{sync::Arc, time::Duration};

use gpui::{
    App, Bounds, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext, WindowHandle,
};

use super::{Browser, WindowContents, page_popups::Entry};
use crate::{
    engine::{Command, Engine, EngineEvent, Recorder, TabId},
    hub::Hub,
};

/// A browser window on an engine that is ready, with the tabs it opened.
pub(super) struct BrowserTest {
    cx: VisualTestContext,
    window: WindowHandle<Browser>,
    recorder: Arc<Recorder>,
}

impl BrowserTest {
    /// Opens a browser window with a tab for each URL, which have loaded their pages. The last one is active.
    pub fn new(cx: &mut TestAppContext, urls: &[&str]) -> Self {
        let (engine, recorder) = Engine::recording();
        let urls: Vec<String> = urls.iter().map(|url| url.to_string()).collect();
        cx.update(|cx| {
            crate::init_app(cx);
            Hub::init_for_test(engine, cx);
            Hub::open_window(WindowContents::Urls(urls.clone()), cx);
        });
        cx.run_until_parked();
        let window = cx
            .update(|cx| Hub::global(cx).handles().first().copied())
            .expect("the browser window opened");
        let mut test = Self {
            cx: VisualTestContext::from_window(window.into(), cx),
            window,
            recorder,
        };
        test.send(EngineEvent::Ready(Ok(())));

        // The engine tells the window each tab's page, as it does once it loads them.
        let tabs: Vec<(TabId, String)> = test
            .commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::CreateTab { tab, text, .. } => Some((tab, text)),
                _ => None,
            })
            .collect();
        for (tab, url) in tabs {
            test.load(tab, &url, "Page");
        }
        // The first tabs open in the background, and the last one shows.
        if let Some(last) = test.tabs().last().copied() {
            test.update(|browser, window, cx| browser.activate_tab(last, window, cx));
        }
        test.commands();
        test
    }

    /// Has the engine say that the tab shows the page.
    pub fn load(&mut self, tab: TabId, url: &str, title: &str) {
        self.send(EngineEvent::UrlChanged(tab, url.into()));
        self.send(EngineEvent::TitleChanged(tab, title.into()));
        self.send(EngineEvent::LoadingChanged(tab, false));
    }

    /// Hands the window an event of the engine, as the hub does, and lets the window take it in.
    pub fn send(&mut self, event: EngineEvent) {
        self.cx.cx.update(|cx| Hub::dispatch(event, cx));
        self.cx.run_until_parked();
    }

    /// The commands that the window gave the engine since the last time this was called.
    pub fn commands(&self) -> Vec<Command> {
        self.recorder.take()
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
        self.cx.run_until_parked();
        result
    }

    /// The window's tabs, in order.
    pub fn tabs(&mut self) -> Vec<TabId> {
        self.read(|browser, _| browser.tabs.iter().map(|tab| tab.id).collect())
    }

    pub fn active_tab(&mut self) -> TabId {
        self.read(|browser, _| browser.active_tab)
            .expect("a tab is active")
    }

    /// Where the element with the debug selector was last drawn, if it was.
    pub fn find(&mut self, selector: &str) -> Option<Bounds<Pixels>> {
        // NB: GPUI looks a selector up by a static string, and a test asks for few.
        let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        self.cx.debug_bounds(selector)
    }

    pub fn shows(&mut self, selector: &str) -> bool {
        self.find(selector).is_some()
    }

    fn center_of(&mut self, selector: &str) -> gpui::Point<Pixels> {
        self.find(selector)
            .unwrap_or_else(|| panic!("nothing shows with the debug selector {selector:?}"))
            .center()
    }

    /// Clicks the middle of the element, as the user would.
    pub fn click(&mut self, selector: &str) {
        let position = self.center_of(selector);
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx.simulate_click(position, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Clicks the element at its vertical middle, a fraction of its width from its left edge, as on a slider.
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
        self.cx.run_until_parked();
    }

    /// Presses the left button at one point, moves to the other in steps, and lets go there, as the user drags.
    pub fn drag(&mut self, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
        self.cx.simulate_mouse_move(from, None, Modifiers::none());
        self.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
        for step in 1..=4 {
            let position = from + (to - from) * (step as f32 / 4.);
            self.cx
                .simulate_mouse_move(position, Some(MouseButton::Left), Modifiers::none());
            self.cx.run_until_parked();
        }
        self.cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
    }

    pub fn right_click(&mut self, selector: &str) {
        let position = self.center_of(selector);
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx
            .simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Presses keys as GPUI writes them, as `cmd-alt-u escape`.
    pub fn keys(&mut self, keystrokes: &str) {
        self.cx.simulate_keystrokes(keystrokes);
        self.cx.run_until_parked();
    }

    /// Types the text into what has the keyboard.
    pub fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// Lets time pass, for what waits on a timer.
    pub fn wait(&mut self, duration: Duration) {
        self.cx.executor().advance_clock(duration);
        self.cx.run_until_parked();
    }

    /// The items of the menu that is open, each with whether it can be picked, the items of submenus after their
    /// submenu's name, as "Developer > View Page Source".
    pub fn menu_items(&mut self) -> Vec<(String, bool)> {
        fn collect(entries: &[Entry], prefix: &str, items: &mut Vec<(String, bool)>) {
            for entry in entries {
                match entry {
                    Entry::Item { label, enabled, .. } => {
                        items.push((format!("{prefix}{label}"), *enabled))
                    }
                    Entry::Submenu(label, entries) => {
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

    /// Picks the item of the open menu, as clicking it does, which closes the menu.
    pub fn choose_menu_item(&mut self, path: &str) {
        fn find(entries: &[Entry], prefix: &str, path: &str) -> Option<Entry> {
            entries.iter().find_map(|entry| match entry {
                Entry::Item { label, .. } if format!("{prefix}{label}") == path => {
                    Some(entry.clone())
                }
                Entry::Submenu(label, entries) => {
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
        self.cx.run_until_parked();
    }
}
