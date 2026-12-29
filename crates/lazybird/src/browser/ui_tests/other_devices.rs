use std::sync::Arc;

use base64::prelude::{BASE64_STANDARD as BASE64, Engine as _};
use gpui::{Modifiers, MouseButton, TestAppContext};

use super::{BrowserTest, sync::Machine};
use crate::{
    browser::Privacy,
    engine::{Command, EngineEvent, HistoryPage},
    hub::Hub,
    sync::{
        SyncClient, machines,
        server::{Account, SyncServer as _, test_support::FakeServer},
    },
};

/// A PNG of one pixel.
const RED_DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
const A: &str = "https://a.example/";
const B: &str = "https://b.example/page";
const C: &str = "https://c.example/";

impl Machine {
    /// The dialog syncs when it opens.
    fn show_sync(&mut self) {
        self.test
            .update(|browser, window, cx| browser.show_sync(&super::super::ShowSync, window, cx));
        self.sync();
    }

    fn rename(&mut self, name: &str) {
        self.show_sync();
        self.test.click("sync-machine-name");
        self.test.keys("secondary-a");
        self.test.type_text(name);
        self.test.keys("escape");
        assert!(!self.test.shows("sync-dialog"));
        self.wait(6);
    }

    fn open_tabs(&mut self, urls: &[&str]) {
        for url in urls {
            self.test
                .update(|browser, window, cx| browser.open_tab(url, window, cx));
        }
        self.test.load_new_tabs();
    }

    /// Opening the list syncs.
    fn show_other_devices(&mut self) {
        self.test.click("tab-view-button");
        self.test.click("tab-view-other-devices");
        self.sync();
    }

    /// The names of the other machines, with the addresses of their tabs.
    fn other_machines(&mut self) -> Vec<(String, Vec<String>)> {
        self.test.read(|_, cx| {
            SyncClient::other_machines(cx)
                .into_iter()
                .map(|(_, machine)| {
                    let urls = machine.tabs.iter().map(|tab| tab.url.clone());
                    (machine.name.clone(), urls.collect())
                })
                .collect()
        })
    }
}

/// The laptop has the tabs A, B and C, and the desktop has the tab A. The desktop shows the tabs of the laptop.
fn laptop_and_desktop(
    laptop: &mut TestAppContext,
    desktop: &mut TestAppContext,
) -> (Machine, Machine, Arc<FakeServer>) {
    let server = Arc::new(FakeServer::default());
    let mut laptop = Machine::new(laptop, &server, &[]);
    laptop.open_tabs(&[B, C]);
    laptop.connect("sync.example.com");
    laptop.test.keys("escape");
    laptop.rename("Laptop");
    let code = laptop.code().unwrap().to_string();
    let mut desktop = Machine::new(desktop, &server, &[]);
    desktop.connect(&code);
    desktop.test.keys("escape");
    desktop.rename("Desktop");
    desktop.show_other_devices();
    (laptop, desktop, server)
}

#[gpui::test]
fn without_sync_the_panel_offers_to_set_it_up(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[A]);
    test.keys("secondary-shift-a");
    test.click("tab-view-other-devices");
    assert!(test.shows("tab-view-no-devices"));
    test.keys("escape");
    assert!(!test.shows("tab-view-panel"));

    test.keys("secondary-shift-a");
    test.click("tab-view-other-devices");
    test.click("tab-view-open-tabs");
    test.type_text("nothing");
    assert!(
        test.shows("tab-view-no-match"),
        "the search has the keyboard again"
    );

    test.click("tab-view-other-devices");
    test.click("tab-view-open-sync");
    assert!(test.shows("sync-address"));
    assert!(!test.shows("tab-view-panel"));
}

#[gpui::test]
fn the_first_machine_is_told_how_to_connect_another(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &[]);
    machine.connect("sync.example.com");
    machine.test.keys("escape");
    machine.show_other_devices();
    assert!(machine.test.shows("tab-view-no-devices"));
    machine.test.click("tab-view-open-sync");
    assert!(machine.test.shows("sync-copy"));
}

#[gpui::test]
fn the_panel_lists_the_tabs_of_the_other_machine(
    laptop: &mut TestAppContext,
    desktop: &mut TestAppContext,
) {
    let (mut laptop, mut desktop, _) = laptop_and_desktop(laptop, desktop);
    assert!(desktop.test.shows("synced-machine: Laptop"));
    assert!(!desktop.test.shows("synced-machine: Desktop"));
    for url in [A, B, C] {
        assert!(desktop.test.shows(&format!("synced-tab: {url}")), "{url}");
    }

    let [a, b, c] = laptop.test.tabs()[..] else {
        panic!("three tabs are open");
    };
    let group = laptop.test.group_tabs(c, b);
    laptop.test.update(|browser, window, cx| {
        browser.group_mut(group).unwrap().name = "Research".into();
        browser.set_tab_pinned(a, true, cx);
        browser.open_tab("https://d.example/", window, cx);
    });
    laptop.test.load_new_tabs();
    laptop.sync();
    // The open panel follows the sync.
    desktop.sync();
    assert!(desktop.test.shows("synced-tab: https://d.example/"));
    for (url, is_pinned, in_group) in [(A, true, false), (B, false, true), (C, false, true)] {
        let shows = |test: &mut BrowserTest, mark| test.shows(&format!("{mark}: {url}"));
        assert_eq!(shows(&mut desktop.test, "synced-pin"), is_pinned, "{url}");
        assert_eq!(shows(&mut desktop.test, "synced-group"), in_group, "{url}");
    }
    desktop.test.type_text("research");
    assert!(desktop.test.shows(&format!("synced-tab: {B}")));
    assert!(!desktop.test.shows(&format!("synced-tab: {A}")));
}

#[gpui::test]
fn a_machine_folds_until_a_search_finds_its_tabs(
    laptop: &mut TestAppContext,
    desktop: &mut TestAppContext,
) {
    let (_, mut desktop, _) = laptop_and_desktop(laptop, desktop);
    let tab = format!("synced-tab: {B}");
    desktop.test.click("synced-machine: Laptop");
    assert!(!desktop.test.shows(&tab));
    desktop.test.keys("escape");
    desktop.show_other_devices();
    let test = &mut desktop.test;
    assert!(!test.shows(&tab), "the panel remembers what is folded");

    test.type_text("b.example");
    assert!(test.shows(&tab));
    test.keys("secondary-a");
    test.type_text("nothing");
    assert!(test.shows("tab-view-no-match"));
    test.keys("secondary-a backspace");
    test.click("synced-machine: Laptop");
    assert!(test.shows(&tab));
}

#[gpui::test]
fn a_tab_of_another_machine_opens_here(laptop: &mut TestAppContext, desktop: &mut TestAppContext) {
    let (_, mut desktop, _) = laptop_and_desktop(laptop, desktop);
    let test = &mut desktop.test;
    test.commands();
    test.click_with(
        &format!("synced-tab: {B}"),
        MouseButton::Middle,
        Modifiers::none(),
    );
    assert_eq!(test.opened_tabs(), [B]);
    assert!(
        test.shows("tab-view-panel"),
        "a tab in the background leaves the panel open"
    );

    test.click(&format!("synced-tab: {C}"));
    assert_eq!(test.opened_tabs(), [C]);
    assert!(!test.shows("tab-view-panel"));

    for (keys, url) in [("down", A), ("up", C), ("down down down down", A)] {
        desktop.show_other_devices();
        let test = &mut desktop.test;
        test.keys("enter");
        assert_eq!(test.opened_tabs(), [""; 0], "nothing is selected yet");
        test.keys(keys);
        test.keys("enter");
        assert_eq!(test.opened_tabs(), [url], "{keys}");
    }
}

#[gpui::test]
fn favicons_come_from_this_machine(laptop: &mut TestAppContext, desktop: &mut TestAppContext) {
    let (_, mut desktop, _) = laptop_and_desktop(laptop, desktop);
    desktop.test.keys("escape");
    desktop.test.commands();
    desktop.test.click("tab-view-button");
    desktop.test.click("tab-view-other-devices");
    let mut asked: Vec<_> = desktop
        .test
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::QuerySiteDetails { address } => Some(address),
            _ => None,
        })
        .collect();
    asked.sort();
    assert_eq!(asked, [A, B, C]);
    desktop.test.send(EngineEvent::SiteDetails {
        address: B.into(),
        page: Some(HistoryPage {
            url: B.into(),
            site_key: "b.example".into(),
            title: String::new(),
            favicon_png: Some(BASE64.decode(RED_DOT).unwrap()),
        }),
    });
    desktop.sync();
    for (url, has_favicon) in [(A, false), (B, true)] {
        let favicon = desktop.test.read(|browser, _| {
            let view = browser.tab_view.as_ref().unwrap();
            view.has_favicon(url)
        });
        assert_eq!(favicon, has_favicon, "{url}");
    }
}

#[gpui::test]
fn a_disconnected_machine_leaves_the_others(
    laptop: &mut TestAppContext,
    desktop: &mut TestAppContext,
) {
    let (mut laptop, mut desktop, _) = laptop_and_desktop(laptop, desktop);
    laptop.show_sync();
    laptop.disconnect();
    desktop.sync();
    assert_eq!(desktop.other_machines(), []);
    assert!(desktop.test.shows("tab-view-no-devices"));
    desktop.test.keys("escape");
    assert!(!desktop.test.shows("tab-view-panel"));
}

#[gpui::test]
fn private_tabs_do_not_sync(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &[]);
    machine.test.update(|_, _, cx| {
        cx.defer(|cx| {
            let private = super::WindowContents::Urls(vec![B.into()]);
            Hub::open_window_with_privacy(private, Privacy::Private, cx)
        })
    });
    machine.connect("sync.example.com");
    let code = machine.code().unwrap();
    let account = Account {
        server: code.server().into(),
        token: code.keys().token,
    };
    let records = server.pull(&account, 0).unwrap().records;
    let record = records
        .iter()
        .find(|record| record.collection == "tabs")
        .expect("the tabs sync");
    let text = code
        .keys()
        .decrypt(&record.id, record.data.as_ref().unwrap())
        .unwrap();
    let synced: machines::Machine = serde_json::from_slice(&text).unwrap();
    let urls: Vec<_> = synced.tabs.iter().map(|tab| tab.url.as_str()).collect();
    assert_eq!(urls, [A]);
}

#[gpui::test]
fn an_empty_name_gives_the_name_of_the_system(
    laptop: &mut TestAppContext,
    desktop: &mut TestAppContext,
) {
    let (mut laptop, mut desktop, _) = laptop_and_desktop(laptop, desktop);
    assert_eq!(desktop.other_machines()[0].0, "Laptop");
    laptop.show_sync();
    laptop.test.click("sync-machine-name");
    laptop.test.keys("secondary-a backspace enter");
    laptop.wait(6);
    desktop.sync();
    assert_eq!(desktop.other_machines()[0].0, "Unnamed Device");
}
