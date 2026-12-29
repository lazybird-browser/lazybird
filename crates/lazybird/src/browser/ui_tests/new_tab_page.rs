use gpui::{TestAppContext, WindowBackgroundAppearance};

use super::BrowserTest;
use crate::{
    browser::Privacy,
    engine::{Command, EngineEvent, HistoryPage},
};

fn pages(urls: &[&str]) -> EngineEvent {
    EngineEvent::TopSites(
        urls.iter()
            .map(|url| HistoryPage {
                url: url.to_string(),
                site_key: url
                    .trim_start_matches("https://")
                    .trim_start_matches("www.")
                    .trim_end_matches('/')
                    .to_owned(),
                title: String::new(),
                favicon_png: None,
            })
            .collect(),
    )
}

fn loads(commands: Vec<Command>) -> Vec<String> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::Load { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

fn top_site_queries(commands: Vec<Command>) -> Vec<usize> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::QueryTopSites { limit } => Some(limit),
            _ => None,
        })
        .collect()
}

impl BrowserTest {
    fn background(&mut self) -> WindowBackgroundAppearance {
        self.read(|browser, _| browser.background_appearance)
    }

    fn new_tab_page_opacity(&mut self) -> f32 {
        self.read(|browser, _| browser.ui_state.borrow().new_tab_page_opacity())
    }
}

#[gpui::test]
fn the_new_tab_page_shows_the_windows_blur_and_a_page_does_not(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    assert!(test.shows("new-tab-page-date"));
    assert_eq!(test.background(), WindowBackgroundAppearance::Blurred);

    let tab = test.active_tab();
    test.load(tab, "https://example.com", "Example");
    assert!(!test.shows("new-tab-page-date"));
    assert_eq!(test.background(), WindowBackgroundAppearance::Opaque);

    test.keys("secondary-t");
    assert!(test.shows("new-tab-page-date"));
    assert_eq!(test.background(), WindowBackgroundAppearance::Blurred);
}

#[gpui::test]
fn the_x_on_a_site_removes_it_and_the_next_site_takes_its_place(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    let sites = [
        "https://www.a.com/",
        "https://b.com/",
        "https://c.com/",
        "https://d.com/",
        "https://e.com/",
        "https://f.com/",
        "https://g.com/",
        "https://h.com/",
        "https://i.com/",
    ];
    test.send(pages(&sites));
    assert!(test.shows("top-site-7"));
    assert!(!test.shows("top-site-8"), "the page shows eight sites");
    test.commands();

    test.click("remove-top-site-0");
    let commands = test.commands();
    assert_eq!(top_site_queries(commands.clone()), [9]);
    assert_eq!(loads(commands), Vec::<String>::new(), "the X opens nothing");

    // The engine still sends the removed site, and a page of its subdomain.
    test.send(pages(&["https://a.com/", "https://news.a.com/"]));
    assert!(!test.shows("top-site-0"));
    test.send(pages(&sites));
    assert!(test.shows("top-site-7"), "the ninth site fills the place");
    test.click("top-site-0");
    assert_eq!(loads(test.commands()), ["https://b.com/"]);
}

#[gpui::test]
fn the_new_tab_pages_menu_shows_removed_sites_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.send(pages(&["https://a.com/", "https://b.com/"]));
    test.click("new-tab-page-settings");
    assert!(
        test.menu_items()
            .contains(&("Show Removed Sites Again".to_owned(), false))
    );
    test.update(|browser, _, cx| browser.close_page_popup(cx));

    test.click("remove-top-site-0");
    test.send(pages(&["https://a.com/", "https://b.com/"]));
    assert!(!test.shows("top-site-1"));
    test.commands();

    test.click("new-tab-page-settings");
    test.choose_menu_item("Show Removed Sites Again");
    assert_eq!(top_site_queries(test.commands()), [8]);
    test.send(pages(&["https://a.com/", "https://b.com/"]));
    assert!(test.shows("top-site-1"));
}

const EIGHT_SITES: [&str; 8] = [
    "https://a.com/",
    "https://b.com/",
    "https://c.com/",
    "https://d.com/",
    "https://e.com/",
    "https://f.com/",
    "https://g.com/",
    "https://h.com/",
];

fn site_queries(commands: Vec<Command>) -> Vec<String> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::QuerySiteDetails { address } => Some(address),
            _ => None,
        })
        .collect()
}

fn details(address: &str, url: &str, site_key: &str, favicon_png: Option<Vec<u8>>) -> EngineEvent {
    EngineEvent::SiteDetails {
        address: address.into(),
        page: Some(HistoryPage {
            url: url.into(),
            site_key: site_key.into(),
            title: "The title in the history".into(),
            favicon_png,
        }),
    }
}

impl BrowserTest {
    fn site_titles(&mut self) -> Vec<String> {
        self.read(|browser, _| {
            let sites = &browser.new_tab_page.top_sites;
            sites.iter().map(|site| site.title.to_string()).collect()
        })
    }

    fn site_has_favicon(&mut self, index: usize) -> bool {
        self.read(|browser, _| browser.new_tab_page.top_sites[index].favicon.is_some())
    }

    fn type_site_url(&mut self, url: &str) {
        self.click("bookmark-url");
        self.keys("secondary-a");
        self.type_text(url);
    }
}

#[gpui::test]
fn a_site_shows_the_title_of_its_page_or_else_its_host(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    let page = |site_key: &str, title: &str| HistoryPage {
        url: format!("https://{site_key}/"),
        site_key: site_key.into(),
        title: title.into(),
        favicon_png: None,
    };
    test.send(EngineEvent::TopSites(vec![
        page("a.com", "Site A"),
        page("b.com", ""),
    ]));
    assert_eq!(test.site_titles(), ["Site A", "b.com"]);
}

#[gpui::test]
fn an_edited_site_keeps_its_place_and_replaces_the_site_that_was_there(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.send(pages(&[
        "https://a.com/",
        "https://b.com/",
        "https://c.com/",
    ]));
    test.commands();

    test.click("edit-top-site-1");
    assert!(test.shows("bookmark-editor"));
    // The name is selected, so typing replaces it.
    test.type_text("My Site");
    test.type_site_url("news.example");
    test.click("bookmark-save");
    let commands = test.commands();
    assert_eq!(site_queries(commands.clone()), ["news.example"]);
    assert_eq!(
        loads(commands),
        Vec::<String>::new(),
        "the pencil opens nothing"
    );
    assert!(
        test.shows("bookmark-editor"),
        "the engine has not read the URL yet"
    );

    test.send(details(
        "news.example",
        "https://news.example/",
        "news.example",
        None,
    ));
    assert!(!test.shows("bookmark-editor"));
    assert_eq!(test.site_titles(), ["a.com", "My Site", "c.com"]);

    test.send(pages(&[
        "https://c.com/",
        "https://b.com/",
        "https://news.example/",
        "https://a.com/",
    ]));
    assert_eq!(test.site_titles(), ["c.com", "My Site", "a.com"]);
    test.commands();
    test.click("top-site-1");
    assert_eq!(loads(test.commands()), ["https://news.example/"]);
}

#[gpui::test]
fn a_new_name_alone_needs_no_answer_from_the_engine(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.send(pages(&["https://a.com/"]));
    test.click("edit-top-site-0");
    test.type_text("My Site");
    test.keys("enter");
    assert!(!test.shows("bookmark-editor"));
    assert_eq!(test.site_titles(), ["My Site"]);
    assert_eq!(site_queries(test.commands()), Vec::<String>::new());

    test.click("edit-top-site-0");
    test.keys("backspace enter");
    assert_eq!(
        test.site_titles(),
        ["a.com"],
        "without a name, the host shows"
    );
}

#[gpui::test]
fn the_fields_of_a_site_stay_open_until_it_has_a_valid_url(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.send(pages(&["https://a.com/"]));
    test.commands();
    test.click("edit-top-site-0");
    test.click("bookmark-url");
    test.keys("secondary-a backspace enter");
    assert!(test.shows("bookmark-error"));
    assert_eq!(site_queries(test.commands()), Vec::<String>::new());

    test.type_text("not a url");
    test.keys("enter");
    assert!(!test.shows("bookmark-error"));
    test.send(EngineEvent::SiteDetails {
        address: "not a url".into(),
        page: None,
    });
    assert!(test.shows("bookmark-error"));

    test.keys("escape");
    assert!(!test.shows("bookmark-editor"));
    assert_eq!(test.site_titles(), ["a.com"]);
}

#[gpui::test]
fn enter_in_the_name_field_keeps_the_name_while_the_engine_reads_the_url(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.send(pages(&["https://a.com/"]));
    test.click("edit-top-site-0");
    test.type_site_url("b.com");
    test.click("bookmark-name");
    test.keys("secondary-a");
    test.type_text("My Site");
    test.keys("secondary-a enter");
    test.send(details("b.com", "https://b.com/", "b.com", None));
    assert_eq!(test.site_titles(), ["My Site"]);
}

#[gpui::test]
fn a_visit_gives_an_edited_site_its_favicon(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.send(pages(&["https://a.com/"]));
    test.click("edit-top-site-0");
    test.type_site_url("b.com#top");
    test.keys("enter");
    test.send(details("b.com#top", "https://b.com/#top", "b.com", None));
    assert!(!test.site_has_favicon(0));

    let favicon = Some(b"favicon".to_vec());
    test.send(details(
        "https://c.com/",
        "https://c.com/",
        "c.com",
        favicon.clone(),
    ));
    assert!(!test.site_has_favicon(0), "this is another page");
    test.send(details(
        "https://b.com/",
        "https://b.com/",
        "b.com",
        favicon,
    ));
    assert!(test.site_has_favicon(0));

    test.send(pages(&[]));
    assert!(test.site_has_favicon(0), "it stays without the history");
}

#[gpui::test]
fn removing_an_edited_site_does_not_bring_back_the_one_it_replaced(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    let visited = ["https://a.com/", "https://b.com/", "https://c.com/"];
    test.send(pages(&visited));
    test.click("edit-top-site-0");
    test.type_site_url("c.com");
    test.keys("enter");
    test.send(details("c.com", "https://c.com/", "c.com", None));
    assert_eq!(test.site_titles(), ["a.com", "b.com"], "the name stays");

    test.click("remove-top-site-0");
    test.send(pages(&visited));
    assert_eq!(test.site_titles(), ["b.com"]);

    test.click("new-tab-page-settings");
    test.choose_menu_item("Show Removed Sites Again");
    test.send(pages(&visited));
    assert_eq!(test.site_titles(), ["a.com", "b.com", "c.com"]);
}

#[gpui::test]
fn the_new_tab_pages_menu_sets_the_number_of_sites(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.send(pages(&EIGHT_SITES));
    test.click("edit-top-site-5");
    test.type_text("Edited");
    test.keys("enter");
    test.commands();

    test.click("new-tab-page-settings");
    test.choose_menu_item("Most Visited Sites > 4");
    assert_eq!(test.site_titles(), ["a.com", "b.com", "c.com", "d.com"]);

    test.click("new-tab-page-settings");
    test.choose_menu_item("Most Visited Sites > None");
    assert!(!test.shows("top-site-0"));

    test.commands();
    test.click("new-tab-page-settings");
    test.choose_menu_item("Most Visited Sites > 12");
    assert_eq!(
        top_site_queries(test.commands()),
        [13],
        "the edited site hides one"
    );
    assert_eq!(test.site_titles()[5], "Edited");
    let more: Vec<String> = (0..13).map(|site| format!("https://{site}.com/")).collect();
    test.send(pages(&more.iter().map(String::as_str).collect::<Vec<_>>()));
    assert!(test.shows("top-site-11"));
    assert!(!test.shows("top-site-12"));
}

#[gpui::test]
fn the_slider_in_the_new_tab_pages_menu_sets_its_opacity(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.click("new-tab-page-settings");
    assert!(test.shows("new-tab-page-opacity-slider"));

    test.click_across("new-tab-page-opacity-slider", 0.25);
    assert_eq!(test.new_tab_page_opacity(), 0.25);
    assert_eq!(test.background(), WindowBackgroundAppearance::Blurred);
    assert!(
        test.shows("new-tab-page-opacity-slider"),
        "the menu stays open, to move the slider again"
    );

    // At full opacity, nothing shows through the page. So the window draws no blur.
    test.click_across("new-tab-page-opacity-slider", 0.99);
    assert_eq!(test.new_tab_page_opacity(), 1.);
    assert_eq!(test.background(), WindowBackgroundAppearance::Opaque);
}

fn png_size(png: &[u8]) -> (u32, u32) {
    let info = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap()
        .info()
        .clone();
    (info.width, info.height)
}

#[gpui::test]
fn a_top_site_s_large_favicon_is_shrunk_to_the_size_it_shows_at(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["about:newtab"]);
    let mut favicon = Vec::new();
    let mut encoder = png::Encoder::new(&mut favicon, 128, 128);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&vec![0xff; 128 * 128 * 4])
        .unwrap();
    test.send(EngineEvent::TopSites(vec![HistoryPage {
        url: "https://example.com".to_string(),
        site_key: "example.com".to_string(),
        title: String::new(),
        favicon_png: Some(favicon),
    }]));
    let shown = test.read(|browser, _| {
        let site = &browser.new_tab_page.top_sites[0];
        site.favicon
            .as_ref()
            .map(|favicon| png_size(favicon.bytes()))
    });
    assert_eq!(shown, Some((52, 52)));
}

#[gpui::test]
fn a_tab_opened_for_a_link_does_not_show_the_new_tab_page_before_the_link_loads(
    cx: &mut TestAppContext,
) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let opener = test.active_tab();
    let window = test.read(|browser, _| browser.window_id);
    let tab = 100;
    test.send(EngineEvent::TabOpened {
        tab,
        opener: Some(opener),
        window: Some(window),
        activate: true,
        is_private: false,
    });
    assert_eq!(test.active_tab(), tab);
    assert!(!test.shows("new-tab-page-date"));
    assert_eq!(test.background(), WindowBackgroundAppearance::Opaque);

    test.load(tab, "https://example.com/link", "Link");
    assert!(!test.shows("new-tab-page-date"));
}

const EXTENSION_PAGE: &str = "extension://new-tab-extension/tab.html";

impl BrowserTest {
    fn location_bar_text(&mut self) -> String {
        self.read(|browser, cx| browser.location_bar.read(cx).text(cx))
    }

    fn active_tab_url(&mut self) -> String {
        self.read(|browser, _| {
            browser
                .active_tab()
                .map(|tab| tab.url.to_string())
                .unwrap_or_default()
        })
    }
}

#[gpui::test]
fn a_new_tab_opens_the_new_tab_page_of_an_extension(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::NewTabPage(EXTENSION_PAGE.into()));

    test.keys("secondary-t");
    assert!(
        !test.shows("new-tab-page-date"),
        "the extension's page shows in place of the browser's"
    );
    assert_eq!(test.active_tab_url(), EXTENSION_PAGE);
    assert_eq!(test.location_bar_text(), "");
    let created: Vec<String> = test
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::CreateTab { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(created, [""], "the engine picks the new tab page");

    let tab = test.active_tab();
    test.load(tab, EXTENSION_PAGE, "New Tab");
    // A focused field keeps what the user types. So the user clicks the page first.
    test.click("page-area");
    assert_eq!(
        test.location_bar_text(),
        "",
        "the page's address stays out of the location bar"
    );
    test.keys("secondary-1");
    assert!(test.location_bar_text().contains("example.com"));
    test.keys("secondary-2");
    assert_eq!(test.location_bar_text(), "");

    test.load(tab, "https://example.org/", "Example");
    assert!(test.location_bar_text().contains("example.org"));
    test.load(tab, EXTENSION_PAGE, "New Tab");
    assert_eq!(test.location_bar_text(), "");
}

#[gpui::test]
fn the_browsers_new_tab_page_comes_back_when_the_extension_lets_it_go(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::NewTabPage(EXTENSION_PAGE.into()));
    test.send(EngineEvent::NewTabPage("about:newtab".into()));

    test.keys("secondary-t");
    assert!(test.shows("new-tab-page-date"));
}

#[gpui::test]
fn a_private_window_keeps_the_browsers_new_tab_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    test.send(EngineEvent::NewTabPage(EXTENSION_PAGE.into()));

    test.keys("secondary-t");
    assert!(test.shows("new-tab-page-date"));
    assert_eq!(test.active_tab_url(), "about:newtab");
}
