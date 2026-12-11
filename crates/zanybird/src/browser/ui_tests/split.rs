use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::Command;

/// The tests show pages as the window does where there is no native view: as copies of their frames.
#[gpui::test]
fn each_pane_of_a_split_shows_the_frames_of_its_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.keys("secondary-\\");
    assert!(test.shows("split"));
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::SetSplitTab { tab: Some(tab), .. } if *tab == first)),
        "the first tab shows in the second pane"
    );

    test.frame(first, 40, 30);
    test.frame(second, 40, 30);
    assert!(test.has_frame(first));
    assert!(test.has_frame(second));
}

#[gpui::test]
fn a_click_in_the_second_pane_goes_to_its_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let first = test.tabs()[0];
    test.keys("secondary-\\");
    test.commands();

    // GPUI reports a change of focus only in the active window.
    test.update(|_, window, _| window.activate_window());
    test.click_across("split", 0.75);
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::MouseEvent { tab, .. } if *tab == first))
    );
    // GPUI reports the change of focus when the window draws.
    assert!(test.shows("split"));
    assert_eq!(test.active_tab(), first);
}
