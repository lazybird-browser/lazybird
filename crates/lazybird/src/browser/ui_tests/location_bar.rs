use std::sync::Arc;

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};

use super::BrowserTest;
use crate::{
    browser::Privacy,
    engine::{
        Command, EngineEvent, ExtensionKeyword, ExtensionSuggestion, LocationBarDestination,
        LocationBarUse, PageAddress, Suggestion, SuggestionKind, TabId, Zoom,
    },
};

/// Ladybird lets Enter go to a site without the user choosing it only when the user goes there often.
fn reddit(goes_there_often: bool) -> Suggestion {
    Suggestion {
        kind: SuggestionKind::History,
        text: "https://www.reddit.com/".into(),
        display_text: "reddit.com".into(),
        title: Some("Reddit".into()),
        subtitle: None,
        can_be_inline_completed: goes_there_often,
        can_be_automatically_selected: goes_there_often,
        is_verbatim: false,
        is_visited_host: false,
        relevance: 1000,
        favicon: None,
    }
}

fn search(text: &str) -> Suggestion {
    Suggestion {
        kind: SuggestionKind::Search,
        text: text.into(),
        display_text: text.into(),
        title: None,
        subtitle: None,
        can_be_inline_completed: false,
        can_be_automatically_selected: true,
        is_verbatim: false,
        is_visited_host: false,
        relevance: 900,
        favicon: None,
    }
}

impl BrowserTest {
    fn location_text(&mut self) -> (String, String) {
        self.read(|browser, cx| {
            let location_bar = browser.location_bar.read(cx);
            (location_bar.text(cx), location_bar.selected_text(cx))
        })
    }

    /// Answers the newest query for suggestions, as the engine does. Returns the query.
    fn answer_suggestions(&mut self, suggestions: Vec<Suggestion>) -> u64 {
        let query = self
            .commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::QuerySuggestions { query, .. } => Some(query),
                _ => None,
            })
            .next_back()
            .expect("the location bar asked for suggestions");
        self.send(EngineEvent::Suggestions {
            query,
            suggestions,
            is_final: true,
        });
        query
    }

    /// The texts of the rows under the field, and the index of the highlighted one.
    fn rows(&mut self) -> (Vec<String>, Option<usize>) {
        self.read(|browser, cx| {
            let location_bar = browser.location_bar.read(cx);
            let texts = location_bar
                .suggestions()
                .iter()
                .map(|suggestion| suggestion.text.clone())
                .collect();
            (texts, location_bar.selected_suggestion())
        })
    }

    /// What the engine learned from the location bar since the last call.
    fn uses(&self) -> Vec<LocationBarUse> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::RecordLocationBarUse(used) => Some(used),
                _ => None,
            })
            .collect()
    }

    fn loads(&self) -> Vec<(String, bool)> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::Load {
                    text,
                    from_location_bar,
                    ..
                } => Some((text, from_location_bar)),
                _ => None,
            })
            .collect()
    }
}

#[gpui::test]
fn typing_completes_to_a_site_the_user_goes_to(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true), search("redd")]);
    assert_eq!(test.location_text(), ("reddit.com".into(), "it.com".into()));

    test.keys("enter");
    assert_eq!(test.loads(), [("https://www.reddit.com/".into(), true)]);
}

#[gpui::test]
fn a_suggestion_that_ladybird_does_not_complete_leaves_the_text_as_typed(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(false), search("redd")]);
    assert_eq!(test.location_text(), ("redd".into(), "".into()));
    assert_eq!(
        test.rows(),
        (
            vec!["redd".into(), "https://www.reddit.com/".into()],
            Some(0)
        ),
        "the row that Enter goes to leads"
    );

    test.keys("enter");
    assert_eq!(test.loads(), [("redd".into(), true)]);
}

#[gpui::test]
fn typing_on_into_the_completion_keeps_it_before_new_suggestions_come(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true)]);

    test.type_text("i");
    assert_eq!(test.location_text(), ("reddit.com".into(), "t.com".into()));

    test.type_text("x");
    assert_eq!(test.location_text(), ("reddix".into(), "".into()));
}

#[gpui::test]
fn deleting_the_completion_keeps_it_away_until_the_user_types_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true)]);

    test.keys("backspace");
    assert_eq!(test.location_text(), ("redd".into(), "".into()));
    test.answer_suggestions(vec![reddit(true)]);
    assert_eq!(test.location_text(), ("redd".into(), "".into()));

    test.type_text("i");
    test.answer_suggestions(vec![reddit(true)]);
    assert_eq!(test.location_text(), ("reddit.com".into(), "t.com".into()));
}

#[gpui::test]
fn new_suggestions_keep_a_completion_the_user_accepted(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    // The engine sends the local suggestions first, then all of them.
    let query = test.answer_suggestions(vec![reddit(true)]);
    test.keys("right");

    test.send(EngineEvent::Suggestions {
        query,
        suggestions: vec![search("redd")],
        is_final: true,
    });
    assert_eq!(test.location_text(), ("reddit.com".into(), "".into()));
}

#[gpui::test]
fn escape_takes_the_completion_back(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true)]);

    test.keys("escape");
    assert_eq!(test.location_text(), ("redd".into(), "".into()));
    assert_eq!(test.rows(), (Vec::new(), None));
}

#[gpui::test]
fn moving_the_caret_back_takes_the_completion_back(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true)]);

    test.keys("left");
    assert_eq!(test.location_text(), ("redd".into(), "".into()));
    test.type_text("y");
    assert_eq!(test.location_text(), ("reddy".into(), "".into()));
}

#[gpui::test]
fn the_rows_change_only_when_the_last_suggestions_come(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("red");
    test.answer_suggestions(vec![reddit(true), search("red")]);
    let shown = vec!["https://www.reddit.com/".to_owned(), "red".to_owned()];
    assert_eq!(test.rows(), (shown.clone(), Some(0)));

    test.type_text("d");
    let query = test
        .commands()
        .into_iter()
        .find_map(|command| match command {
            Command::QuerySuggestions { query, .. } => Some(query),
            _ => None,
        })
        .expect("the location bar asked for suggestions");
    test.send(EngineEvent::Suggestions {
        query,
        suggestions: vec![reddit(true)],
        is_final: false,
    });
    assert_eq!(test.rows().0, shown);

    test.send(EngineEvent::Suggestions {
        query,
        suggestions: vec![reddit(true), search("redd"), search("reddit")],
        is_final: true,
    });
    assert_eq!(test.rows().0, ["https://www.reddit.com/", "redd", "reddit"]);
}

#[gpui::test]
fn clearing_the_field_closes_the_rows(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("r");
    test.answer_suggestions(vec![search("r")]);
    assert_eq!(test.rows().0, ["r"]);

    test.keys("backspace");
    assert_eq!(test.location_text(), ("".into(), "".into()));
    assert_eq!(test.rows().0, Vec::<String>::new());
}

#[gpui::test]
fn deleting_nothing_does_not_hold_back_the_next_completion(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l backspace backspace");
    test.type_text("r");
    test.answer_suggestions(vec![reddit(true)]);
    assert_eq!(
        test.location_text(),
        ("reddit.com".into(), "eddit.com".into())
    );
}

/// The end-to-end test `the_location_bar_shows_the_address_decoded` checks that the field shows the whole address while
/// the user edits: a test window does not tell the field that it has the focus.
#[gpui::test]
fn the_field_shows_the_display_text_from_the_engine(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::UrlChanged {
        tab,
        url: "https://www.xn--bcher-kva.de/stra%C3%9Fe".into(),
        address: PageAddress {
            address_text: "https://www.bücher.de/straße".into(),
            display_text: "bücher.de/straße".into(),
            ..Default::default()
        },
    });
    assert_eq!(test.location_text(), ("bücher.de/straße".into(), "".into()));
}

#[gpui::test]
fn only_a_page_that_the_engine_reports_as_insecure_shows_not_secure(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["http://localhost:3000/"]);
    assert!(!test.shows("not-secure"));

    let tab = test.active_tab();
    test.send(EngineEvent::UrlChanged {
        tab,
        url: "http://example.com/".into(),
        address: PageAddress {
            is_insecure: true,
            ..Default::default()
        },
    });
    assert!(test.shows("not-secure"));

    test.keys("secondary-t");
    assert!(!test.shows("not-secure"), "the new tab has its own address");
}

fn used(
    input: &str,
    destination: &str,
    kind: LocationBarDestination,
    explicit: bool,
) -> LocationBarUse {
    LocationBarUse {
        input: input.into(),
        destination: destination.into(),
        destination_kind: kind,
        was_explicit: explicit,
    }
}

#[gpui::test]
fn taking_the_completion_teaches_the_engine(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true), search("redd")]);
    test.keys("enter");
    assert_eq!(
        test.uses(),
        [used(
            "redd",
            "https://www.reddit.com/",
            LocationBarDestination::Url,
            false
        )]
    );
}

#[gpui::test]
fn a_suggestion_the_user_chooses_teaches_the_engine(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true), search("redd")]);
    test.keys("down enter");
    assert_eq!(
        test.uses(),
        [used("redd", "redd", LocationBarDestination::Search, true)]
    );
}

#[gpui::test]
fn a_click_on_a_suggestion_goes_there(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true), search("redd")]);
    test.click("suggestion-1");
    assert_eq!(
        loads_with_kind(&test),
        [("redd".into(), LocationBarDestination::Search)]
    );
}

#[gpui::test]
fn typed_text_teaches_the_engine(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    // GPUI reports a change of focus only in the active window.
    test.update(|_, window, _| window.activate_window());
    test.keys("secondary-l");
    test.type_text("reddit.com");
    test.keys("enter");
    assert_eq!(
        test.uses(),
        [used(
            "reddit.com",
            "reddit.com",
            LocationBarDestination::Url,
            false
        )]
    );

    // Enter on the URL that the field shows is not something the user typed.
    let tab = test.active_tab();
    test.load(tab, "https://www.reddit.com/", "Reddit");
    test.keys("secondary-l");
    // A simulated Enter types over the selection. So the caret moves off it first.
    test.keys("right enter");
    let commands = test.commands();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, Command::Load { .. })),
        "{commands:?}"
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::RecordLocationBarUse(_)))
    );
}

#[gpui::test]
fn enter_on_the_unchanged_address_loads_the_url_itself(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, window, _| window.activate_window());
    let tab = test.active_tab();
    let url = "https://example.com/a%20b";
    test.send(EngineEvent::UrlChanged {
        tab,
        url: url.into(),
        address: PageAddress {
            address_text: "a page of two words".into(),
            display_text: "example.com/a b".into(),
            ..Default::default()
        },
    });
    test.keys("secondary-l right enter");
    assert_eq!(
        loads_with_kind(&test),
        [(url.into(), LocationBarDestination::Url)]
    );
}

#[gpui::test]
fn a_private_window_asks_for_private_suggestions(cx: &mut TestAppContext) {
    for privacy in [Privacy::Normal, Privacy::Private] {
        let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], privacy);
        test.keys("secondary-l");
        test.type_text("r");
        let queries: Vec<bool> = test
            .commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::QuerySuggestions { is_private, .. } => Some(is_private),
                _ => None,
            })
            .collect();
        assert_eq!(queries, [privacy.is_private()]);
    }
}

#[gpui::test]
fn a_private_window_teaches_the_engine_nothing(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    test.keys("secondary-l");
    test.type_text("reddit.com");
    test.keys("enter");
    assert_eq!(test.uses(), []);
}

#[gpui::test]
fn a_suggestion_shows_its_page_s_favicon(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    let favicon = Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::PNG,
        b"png".to_vec(),
    ));
    test.answer_suggestions(vec![
        Suggestion {
            favicon: Some(favicon),
            ..reddit(true)
        },
        search("redd"),
    ]);
    assert!(test.shows("suggestion-favicon-0"));
    assert!(!test.shows("suggestion-favicon-1"));
}

#[gpui::test]
fn the_zoom_shows_while_it_is_not_100_percent_and_a_click_resets_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tab = test.active_tab();
    assert!(!test.shows("zoom-button"));

    test.send(EngineEvent::ZoomChanged(tab, 1.1));
    assert!(test.shows("zoom-button"));

    let other = test.tabs().into_iter().find(|&other| other != tab).unwrap();
    test.click(&format!("tab-{other}"));
    assert!(!test.shows("zoom-button"));
    test.click(&format!("tab-{tab}"));
    assert!(test.shows("zoom-button"));

    test.commands();
    test.click("zoom-button");
    assert!(test.commands().contains(&Command::Zoom {
        tab,
        zoom: Zoom::Reset
    }));

    test.send(EngineEvent::ZoomChanged(tab, 1.));
    assert!(!test.shows("zoom-button"));
}

#[gpui::test]
fn a_typed_address_stays_while_the_window_is_inactive(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com/"]);
    test.update(|_, window, _| window.activate_window());
    test.keys("secondary-l");
    test.type_text("ladybird.o");

    test.answer_suggestions(vec![search("ladybird.o")]);

    test.deactivate_window();
    assert_eq!(test.location_text().0, "ladybird.o");
    assert_eq!(test.rows().0, Vec::<String>::new());

    test.update(|_, window, _| window.activate_window());
    assert_eq!(test.location_text().0, "ladybird.o");
    assert_eq!(test.rows().0, ["ladybird.o"]);
    test.type_text("rg");
    assert_eq!(test.location_text().0, "ladybird.org");
}

#[gpui::test]
fn leaving_the_field_while_the_window_is_inactive_shows_the_url_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com/"]);
    test.update(|_, window, _| window.activate_window());
    let url = test.location_text().0;
    test.keys("secondary-l");
    test.type_text("ladybird.o");
    test.deactivate_window();

    test.update(|browser, window, cx| window.focus(&browser.page_focus, cx));
    test.update(|_, window, _| window.activate_window());
    assert_eq!(test.location_text().0, url);

    test.keys("secondary-l");
    assert_eq!(test.location_text().1, "https://example.com/");
}

#[gpui::test]
fn keys_that_come_before_the_field_draws_its_focus_stay(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com/"]);
    test.update(|_, window, _| window.activate_window());
    test.update(|browser, window, cx| {
        browser.focus_location_bar(window, cx);
        window.defer(cx, |window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("a").unwrap(), cx);
        });
    });
    assert_eq!(test.location_text().0, "a");
}

/// The kinds of the destinations that the tabs loaded from the location bar since the last call.
fn loads_with_kind(test: &BrowserTest) -> Vec<(String, LocationBarDestination)> {
    test.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::Load {
                text,
                destination_kind,
                from_location_bar: true,
                ..
            } => Some((text, destination_kind)),
            _ => None,
        })
        .collect()
}

/// `setup.py` reads as an address too. So the engine must know that the user chose the search.
fn choose_the_search_for_setup_py(test: &mut BrowserTest) {
    test.keys("secondary-l");
    test.type_text("setup.py");
    test.answer_suggestions(vec![search("setup.py")]);
    test.keys("down enter");
}

#[gpui::test]
fn a_chosen_search_loads_as_a_search(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    choose_the_search_for_setup_py(&mut test);
    assert_eq!(
        loads_with_kind(&test),
        [("setup.py".into(), LocationBarDestination::Search)]
    );
}

#[gpui::test]
fn a_chosen_search_loads_as_a_search_in_a_private_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    choose_the_search_for_setup_py(&mut test);
    assert_eq!(
        loads_with_kind(&test),
        [("setup.py".into(), LocationBarDestination::Search)]
    );
}

#[gpui::test]
fn a_typed_address_loads_as_an_address(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("setup.py");
    test.keys("enter");
    assert_eq!(
        loads_with_kind(&test),
        [("setup.py".into(), LocationBarDestination::Url)]
    );
}

#[gpui::test]
fn a_chosen_search_opens_as_a_search_in_a_window_without_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::TabClosed(tab));
    assert!(test.tabs().is_empty());

    choose_the_search_for_setup_py(&mut test);
    let opened: Vec<_> = test
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::CreateTab {
                text,
                destination_kind,
                ..
            } => Some((text, destination_kind)),
            _ => None,
        })
        .collect();
    assert_eq!(
        opened,
        [("setup.py".into(), LocationBarDestination::Search)]
    );
}

#[gpui::test]
fn enter_with_the_secondary_key_opens_a_new_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.change_url(tab, "https://example.com/");
    let (before, _) = test.location_text();
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true), search("redd")]);
    test.keys("secondary-enter");
    assert_eq!(test.opened_tabs(), ["https://www.reddit.com/"]);
    assert_ne!(test.active_tab(), tab);

    test.click(&format!("tab-{tab}"));
    assert_eq!(test.location_text().0, before, "the first tab stays");

    // The next Enter goes there in the tab again.
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true), search("redd")]);
    test.keys("enter");
    assert_eq!(test.loads(), [("https://www.reddit.com/".into(), true)]);
}

#[gpui::test]
fn a_suggestion_opens_in_a_new_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let secondary = test.secondary_key();
    for (button, modifiers) in [
        (MouseButton::Left, secondary),
        (MouseButton::Middle, Modifiers::none()),
    ] {
        test.keys("secondary-l");
        test.type_text("redd");
        test.answer_suggestions(vec![search("redd"), reddit(false)]);
        test.click_with("suggestion-1", button, modifiers);
        assert_eq!(
            test.opened_tabs(),
            ["https://www.reddit.com/"],
            "{button:?}"
        );
        assert!(!test.shows("suggestion-1"), "{button:?}");
    }
}

#[gpui::test]
fn the_menu_pastes_and_goes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("typed");
    test.right_click("location-field");
    assert!(
        test.menu_items().contains(&("Paste and Go".into(), false)),
        "nothing is copied: {:?}",
        test.menu_items()
    );
    assert_eq!(test.location_text().0, "typed", "the menu leaves the text");

    test.copy_text("https://example.com/a\n  /long/path\n");
    test.right_click("location-field");
    test.commands();
    test.choose_menu_item("Paste and Go");
    assert_eq!(
        test.loads(),
        [("https://example.com/a/long/path".into(), true)]
    );

    test.copy_text("drinking\nbird");
    test.right_click("location-field");
    let secondary = test.secondary_key();
    test.cx.simulate_modifiers_change(secondary);
    test.commands();
    test.choose_menu_item("Paste and Go");
    assert_eq!(test.opened_tabs(), ["drinking bird"]);
}

#[gpui::test]
fn the_menu_edits_the_field(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("typed");
    test.copy_text(" more");
    // A right click beside the text would move the caret there.
    let button = test.find("site-settings-button").unwrap();
    let on_text = point(button.right() + px(20.), button.center().y);
    test.right_click_at(on_text);
    test.choose_menu_item("Select All");
    test.right_click_at(on_text);
    test.choose_menu_item("Copy");
    test.right_click("location-field");
    test.choose_menu_item("Paste");
    assert_eq!(test.location_text().0, "typedtyped");
}

const NOTES_LOAD: u64 = 5;

/// The commands about the input of extensions, since the last call.
fn extension_input(test: &BrowserTest) -> Vec<Command> {
    test.commands()
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                Command::ChangeExtensionInput { .. }
                    | Command::EnterExtensionInput { .. }
                    | Command::DeleteExtensionSuggestion { .. }
                    | Command::QuerySuggestions { .. }
                    | Command::RecordLocationBarUse(_)
                    | Command::Load { .. }
            )
        })
        .collect()
}

fn add_keyword(test: &mut BrowserTest, runs_in_private_windows: bool) {
    test.send(EngineEvent::ExtensionKeywords(vec![ExtensionKeyword {
        extension_load: NOTES_LOAD,
        keyword: "notes".into(),
        description: "Search your notes".into(),
        runs_in_private_windows,
    }]));
}

/// Types text for the extension, which answers with two suggestions.
fn type_for_the_extension(test: &mut BrowserTest) {
    let tab = test.active_tab();
    test.keys("secondary-l");
    test.type_text("notes mi");
    let query = extension_input(test)
        .into_iter()
        .filter_map(|command| match command {
            Command::ChangeExtensionInput { query, text, .. } if text == "notes mi" => Some(query),
            _ => None,
        })
        .next_back()
        .expect("the extension hears of the text");
    let suggestion = |id, content: &str, description: &str| ExtensionSuggestion {
        id,
        content: content.into(),
        description: description.into(),
        is_deletable: true,
    };
    test.send(EngineEvent::ExtensionSuggestions {
        tab,
        extension_load: NOTES_LOAD,
        query,
        suggestions: vec![
            suggestion(11, "milk", "Buy milk"),
            suggestion(12, "mint", "Plant mint"),
        ],
    });
}

#[gpui::test]
fn text_after_a_keyword_goes_to_its_extension(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    add_keyword(&mut test, false);
    let tab = test.active_tab();
    type_for_the_extension(&mut test);
    assert_eq!(
        test.rows(),
        (
            vec!["notes mi".into(), "notes milk".into(), "notes mint".into()],
            Some(0)
        )
    );
    let title =
        test.read(|browser, cx| browser.location_bar.read(cx).suggestions()[0].title.clone());
    assert_eq!(title.as_deref(), Some("Search your notes"));

    test.keys("enter");
    assert_eq!(
        extension_input(&test),
        [Command::EnterExtensionInput {
            tab,
            extension_load: NOTES_LOAD,
            suggestion: 0,
            text: "notes mi".into(),
            in_new_tab: false,
        }],
        "it is no search, and the engine learns nothing from it"
    );
    assert_eq!(test.location_text().0, "https://example.com");
    assert_eq!(test.rows().0, Vec::<String>::new());
}

#[gpui::test]
fn the_user_picks_a_suggestion_of_an_extension(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    add_keyword(&mut test, false);
    let entered = |tab, suggestion, text: &str, in_new_tab| Command::EnterExtensionInput {
        tab,
        extension_load: NOTES_LOAD,
        suggestion,
        text: text.into(),
        in_new_tab,
    };
    let tab = test.active_tab();
    type_for_the_extension(&mut test);
    test.keys("down secondary-enter");
    assert_eq!(
        extension_input(&test),
        [entered(tab, 11, "notes milk", true)]
    );

    type_for_the_extension(&mut test);
    test.click("suggestion-2");
    assert_eq!(
        extension_input(&test),
        [entered(tab, 12, "notes mint", false)]
    );
}

#[gpui::test]
fn shift_delete_deletes_a_suggestion_of_an_extension(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    add_keyword(&mut test, false);
    let tab = test.active_tab();
    type_for_the_extension(&mut test);
    test.keys("down shift-delete");
    assert_eq!(
        extension_input(&test),
        [Command::DeleteExtensionSuggestion {
            tab,
            extension_load: NOTES_LOAD,
            suggestion: 11,
        }]
    );
    assert_eq!(test.rows().1, Some(2), "the next row is highlighted");

    test.keys("escape escape secondary-l");
    test.type_text("example");
    test.keys("home shift-delete");
    let text = test.location_text().0;
    assert!(
        text == "xample" || (!cfg!(target_os = "macos") && text == "example"),
        "the key keeps its use in the field elsewhere: {text}"
    );
}

#[gpui::test]
fn an_extension_hears_when_the_user_stops_or_changes_the_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    add_keyword(&mut test, false);
    let changes = |test: &BrowserTest| -> Vec<(TabId, String)> {
        extension_input(test)
            .into_iter()
            .filter_map(|command| match command {
                Command::ChangeExtensionInput { tab, text, .. } => Some((tab, text)),
                _ => None,
            })
            .collect()
    };
    let tab = test.active_tab();
    type_for_the_extension(&mut test);
    test.keys("escape");
    assert_eq!(changes(&test), [], "Escape closes only the list");
    test.keys("escape");
    assert_eq!(changes(&test), [(tab, String::new())]);

    type_for_the_extension(&mut test);
    changes(&test);
    test.keys("ctrl-tab");
    assert_ne!(test.active_tab(), tab);
    assert_eq!(changes(&test), [(tab, String::new())]);
}

#[gpui::test]
fn a_private_window_has_only_the_keywords_of_extensions_that_run_there(cx: &mut TestAppContext) {
    for runs_in_private_windows in [false, true] {
        let mut test =
            BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
        add_keyword(&mut test, runs_in_private_windows);
        test.keys("secondary-l");
        test.type_text("notes x");
        let reached = extension_input(&test)
            .iter()
            .any(|command| matches!(command, Command::ChangeExtensionInput { .. }));
        assert_eq!(reached, runs_in_private_windows);
    }
}
