//! The controls of a page that the browser draws: the options of a `<select>`, and the pickers of files, dates and
//! colors.

use std::path::PathBuf;

use gpui::{Modifiers, TestAppContext, point, px};

use super::BrowserTest;
use crate::engine::{
    Command, DatePickerRequest, EngineEvent, PageQuestion, SelectDropdown, SelectItem, TabId,
};

fn option(id: u32, label: &str) -> SelectItem {
    SelectItem::Option {
        id,
        label: label.into(),
        selected: id == 1,
        disabled: id == 3,
        in_group: id >= 2,
    }
}

fn birds(request: u64) -> SelectDropdown {
    SelectDropdown {
        request,
        rect: (20., 20., 200., 30.),
        items: vec![
            option(0, "Any bird"),
            option(1, "Robin"),
            SelectItem::Separator,
            SelectItem::Group("Water birds".into()),
            option(2, "Heron"),
            option(3, "Dodo"),
        ],
    }
}

fn picks(commands: Vec<Command>) -> Vec<(u64, Option<u32>)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::SelectDropdownClosed { request, item, .. } => Some((request, item)),
            _ => None,
        })
        .collect()
}

fn dates(commands: Vec<Command>) -> Vec<Option<String>> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::DatePickerClosed { value, .. } => Some(value),
            _ => None,
        })
        .collect()
}

fn colors(commands: Vec<Command>) -> Vec<(gpui::Rgba, bool)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::ColorPickerUpdate {
                picker: 7,
                color,
                closed,
                ..
            } => Some((color?, closed)),
            _ => None,
        })
        .collect()
}

impl BrowserTest {
    /// The tab shows a page, so the window knows where the page is.
    fn with_page(cx: &mut TestAppContext) -> (Self, TabId) {
        let mut test = Self::new(cx, &["https://example.com"]);
        let tab = test.active_tab();
        test.frame(tab, 800, 600);
        test.commands();
        (test, tab)
    }

    fn pick_date(&mut self, tab: TabId, input_type: &str, value: &str) {
        self.pick_date_between(tab, input_type, value, "", "");
    }

    fn pick_date_between(
        &mut self,
        tab: TabId,
        input_type: &str,
        value: &str,
        minimum: &str,
        maximum: &str,
    ) {
        self.send(EngineEvent::DatePicker(
            tab,
            DatePickerRequest {
                input_type: input_type.into(),
                value: value.into(),
                minimum: minimum.into(),
                maximum: maximum.into(),
            },
        ));
        assert!(self.shows("page-dialog"));
        self.commands();
    }

    /// `week` counts the rows of the month from 0, and `weekday` the days from Sunday.
    fn click_day(&mut self, week: usize, weekday: usize) {
        const PADDING: f32 = 13.;
        const ITEM: f32 = 32.;
        let calendar = self.find("date-calendar").expect("the calendar shows");
        let column = (calendar.size.width - px(2. * PADDING)) / 7.;
        // The month's name and the weekdays are above the days.
        let position = calendar.origin
            + point(
                px(PADDING) + column * (weekday as f32 + 0.5),
                px(PADDING + 2. + ITEM * (week as f32 + 2.5)),
            );
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx.simulate_click(position, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }
}

#[gpui::test]
fn the_options_of_a_select_show_and_answer_with_the_pick(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.send(EngineEvent::SelectDropdown(tab, birds(5)));
    assert_eq!(
        test.menu_items(),
        [
            ("Any bird".to_owned(), true),
            ("Robin".to_owned(), true),
            ("    Heron".to_owned(), true),
            ("    Dodo".to_owned(), false),
        ]
    );
    // The open list starts at the chosen option, Robin.
    test.keys("down enter");
    assert_eq!(picks(test.commands()), [(5, Some(2))]);
    assert_eq!(test.menu_labels(), [""; 0]);
}

#[gpui::test]
fn typing_moves_to_the_option_that_starts_with_the_text(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.send(EngineEvent::SelectDropdown(tab, birds(5)));
    test.type_text("an");
    test.keys("enter");
    assert_eq!(picks(test.commands()), [(5, Some(0))]);
}

#[gpui::test]
fn a_space_picks_the_highlighted_option(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.send(EngineEvent::SelectDropdown(tab, birds(5)));
    test.keys("space");
    assert_eq!(picks(test.commands()), [(5, Some(1))]);
}

#[gpui::test]
fn closing_a_select_answers_with_no_pick(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.send(EngineEvent::SelectDropdown(tab, birds(5)));
    test.keys("escape");
    assert_eq!(picks(test.commands()), [(5, None)]);

    // The page closed this one itself, so it waits for no answer.
    test.send(EngineEvent::SelectDropdown(tab, birds(6)));
    test.send(EngineEvent::SelectDropdownClosed(tab));
    assert_eq!(test.menu_labels(), [""; 0]);
    assert_eq!(picks(test.commands()), []);
}

#[gpui::test]
fn the_page_has_the_keyboard_again_after_it_closes_its_select(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.send(EngineEvent::SelectDropdown(tab, birds(5)));
    assert!(!test.update(|browser, window, _| browser.page_focus.is_focused(window)));
    test.send(EngineEvent::SelectDropdownClosed(tab));
    assert!(test.update(|browser, window, _| browser.page_focus.is_focused(window)));
}

#[gpui::test]
fn a_select_of_a_hidden_tab_does_not_open(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let [hidden, active] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.frame(active, 800, 600);
    test.commands();
    test.send(EngineEvent::SelectDropdown(hidden, birds(5)));
    assert_eq!(test.menu_labels(), [""; 0]);
    assert_eq!(picks(test.commands()), [(5, None)]);
}

#[gpui::test]
fn suggestions_leave_the_keyboard_to_the_page(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.update(|browser, window, cx| browser.focus_page(window, cx));
    test.send(EngineEvent::SelectDropdown(
        tab,
        SelectDropdown {
            request: 5,
            rect: (20., 20., 200., 30.),
            items: vec![
                SelectItem::Suggestion {
                    id: 0,
                    label: "".into(),
                    value: "robin".into(),
                },
                SelectItem::Suggestion {
                    id: 1,
                    label: "Ardea cinerea".into(),
                    value: "heron".into(),
                },
            ],
        },
    ));
    assert_eq!(test.menu_labels(), ["robin", "heron — Ardea cinerea"]);
    assert!(test.update(|browser, window, _| browser.page_focus.is_focused(window)));
}

#[gpui::test]
fn the_files_that_the_user_chooses_reach_the_page(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    let files = |commands: Vec<Command>| -> Vec<Vec<PathBuf>> {
        commands
            .into_iter()
            .filter_map(|command| match command {
                Command::FilePickerClosed { paths, .. } => Some(paths),
                _ => None,
            })
            .collect()
    };
    let picker = |allow_multiple| EngineEvent::FilePicker {
        tab,
        allow_multiple,
        accept: vec!["image/*".into()],
    };
    test.send(picker(true));
    test.choose_files(Some(&["/tmp/a.png", "/tmp/b.png"]));
    assert_eq!(
        files(test.commands()),
        [[PathBuf::from("/tmp/a.png"), PathBuf::from("/tmp/b.png")]]
    );

    test.send(picker(false));
    test.choose_files(None);
    assert_eq!(
        files(test.commands()),
        [Vec::<PathBuf>::new()],
        "the page hears that the user cancelled"
    );
}

#[gpui::test]
fn a_click_on_a_day_picks_the_date(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.pick_date(tab, "date", "2026-12-01");
    // December 2026 starts on a Tuesday.
    test.click_day(2, 4);
    assert_eq!(dates(test.commands()), [Some("2026-12-17".to_owned())]);
    assert!(!test.shows("page-dialog"));

    test.pick_date(tab, "month", "2026-12");
    test.click_day(2, 4);
    assert_eq!(dates(test.commands()), [Some("2026-12".to_owned())]);

    test.pick_date(tab, "week", "2026-W50");
    test.click_day(2, 4);
    assert_eq!(dates(test.commands()), [Some("2026-W51".to_owned())]);
}

#[gpui::test]
fn a_day_outside_the_range_of_the_input_cannot_be_picked(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.pick_date_between(tab, "date", "2026-12-15", "2026-12-10", "2026-12-16");
    test.click_day(2, 4);
    test.click_day(1, 0);
    assert_eq!(dates(test.commands()), []);
    test.click_day(2, 3);
    assert_eq!(dates(test.commands()), [Some("2026-12-16".to_owned())]);
}

#[gpui::test]
fn a_date_can_be_cleared_or_left_alone(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.pick_date(tab, "date", "2026-12-01");
    test.click("date-clear");
    assert_eq!(dates(test.commands()), [Some(String::new())]);

    test.pick_date(tab, "date", "2026-12-01");
    test.click("date-cancel");
    assert_eq!(dates(test.commands()), [None]);

    test.pick_date(tab, "date", "2026-12-01");
    test.keys("escape");
    assert_eq!(dates(test.commands()), [None]);
}

#[gpui::test]
fn a_time_that_cannot_be_read_keeps_the_picker_open(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.pick_date(tab, "time", "08:00");
    test.keys("secondary-a");
    test.type_text("25:00");
    test.keys("enter");
    assert!(test.shows("date-error"));
    assert_eq!(dates(test.commands()), []);

    test.keys("secondary-a");
    test.type_text("2:05 pm");
    test.click("date-accept");
    assert_eq!(dates(test.commands()), [Some("14:05".to_owned())]);
    assert!(!test.shows("page-dialog"));
}

#[gpui::test]
fn a_date_with_a_time_waits_for_ok(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.pick_date(tab, "datetime-local", "2026-12-01T09:30");
    test.click_day(2, 4);
    assert_eq!(dates(test.commands()), []);
    test.click("date-accept");
    assert_eq!(
        dates(test.commands()),
        [Some("2026-12-17T09:30".to_owned())]
    );
}

#[gpui::test]
fn the_page_sees_a_color_before_the_user_accepts_it(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    let initial = gpui::rgb(0x112233);
    test.send(EngineEvent::ColorPicker(tab, 7, initial));
    test.commands();
    test.click("swatch-6");
    let swatch = gpui::rgb(0xe6194b);
    assert_eq!(colors(test.commands()), [(swatch, false)]);

    test.click("color-hex");
    test.keys("secondary-a");
    test.type_text("#336699");
    let typed = gpui::rgb(0x336699);
    assert_eq!(colors(test.commands()).last(), Some(&(typed, false)));
    test.click("color-accept");
    assert_eq!(colors(test.commands()), [(typed, true)]);
    assert!(!test.shows("page-dialog"));

    test.send(EngineEvent::ColorPicker(tab, 7, initial));
    test.click("swatch-6");
    test.commands();
    test.click("color-cancel");
    assert_eq!(
        colors(test.commands()),
        [(initial, true)],
        "cancelling gives the page its color back"
    );
}

#[gpui::test]
fn a_date_picker_goes_away_with_the_frame_that_asked(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.pick_date(tab, "date", "2026-12-01");
    test.send(EngineEvent::QuestionWithdrawn(tab, PageQuestion::Dialog));
    assert!(test.shows("page-dialog"), "only the dialog was withdrawn");
    test.send(EngineEvent::QuestionWithdrawn(
        tab,
        PageQuestion::DatePicker,
    ));
    assert!(!test.shows("page-dialog"));
    assert_eq!(dates(test.commands()), []);
}

#[gpui::test]
fn a_color_picker_goes_away_with_the_frame_that_asked(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.send(EngineEvent::ColorPicker(tab, 7, gpui::rgb(0x112233)));
    test.commands();
    test.send(EngineEvent::QuestionWithdrawn(
        tab,
        PageQuestion::DatePicker,
    ));
    assert!(
        test.shows("page-dialog"),
        "only a date picker was withdrawn"
    );
    test.send(EngineEvent::QuestionWithdrawn(
        tab,
        PageQuestion::ColorPicker,
    ));
    assert!(!test.shows("page-dialog"));
    assert_eq!(colors(test.commands()), []);
}

#[gpui::test]
fn files_chosen_for_a_frame_that_is_gone_go_nowhere(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::with_page(cx);
    test.send(EngineEvent::FilePicker {
        tab,
        allow_multiple: false,
        accept: vec![],
    });
    test.send(EngineEvent::QuestionWithdrawn(
        tab,
        PageQuestion::FilePicker,
    ));
    test.choose_files(Some(&["/tmp/a.png"]));
    assert!(
        !test
            .commands()
            .iter()
            .any(|command| matches!(command, Command::FilePickerClosed { .. }))
    );
}
