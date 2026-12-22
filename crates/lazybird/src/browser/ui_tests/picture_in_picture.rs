use std::time::Duration;

use gpui::{Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

use super::BrowserTest;
use crate::{
    engine::{
        Command, EngineEvent, PictureInPictureChange, PictureInPictureEvent, PictureInPictureSize,
        TabId,
    },
    picture_in_picture,
};

/// The engine gives the window of a tab's video an ID of its own, as it does a tab.
const WINDOW_TAB: TabId = 1 << 63;

impl BrowserTest {
    fn send_picture_in_picture(&mut self, owner_tab: TabId, event: PictureInPictureEvent) {
        self.send(EngineEvent::PictureInPicture(PictureInPictureChange {
            tab: WINDOW_TAB,
            owner_tab,
            event,
        }));
    }

    fn open_picture_in_picture(&mut self, owner_tab: TabId) -> VisualTestContext {
        self.send_picture_in_picture(
            owner_tab,
            PictureInPictureEvent::Open {
                size: PictureInPictureSize {
                    size: size(400., 225.),
                    minimum: size(240., 135.),
                    maximum: size(1200., 675.),
                },
                layer: None,
            },
        );
        let handle = self
            .cx
            .update(|_, cx| picture_in_picture::handle_of(WINDOW_TAB, cx))
            .expect("the picture-in-picture window opened");
        VisualTestContext::from_window(handle.into(), &self.cx)
    }

    fn scripts_run_on(&mut self, tab: TabId) -> Vec<String> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::RunScript {
                    tab: script_tab,
                    script,
                } if script_tab == tab => Some(script),
                _ => None,
            })
            .collect()
    }
}

/// Moves the pointer, and draws the frame that shows what the move changed.
fn move_pointer(window: &mut VisualTestContext, position: Point<Pixels>) {
    window.simulate_mouse_move(position, None, Modifiers::default());
    window.run_until_parked_with_frame();
}

#[gpui::test]
fn a_loaded_page_gets_the_button_that_pops_out_its_videos(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load(tab, "https://example.com/video", "Video");
    let scripts = test.scripts_run_on(tab);
    assert_eq!(scripts.len(), 1);
    assert!(scripts[0].contains("requestPictureInPicture"));
}

#[gpui::test]
fn the_window_opens_and_closes_as_the_engine_says(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let mut window = test.open_picture_in_picture(tab);
    assert!(window.debug_bounds("picture-in-picture").is_some());
    assert_eq!(cx.windows().len(), 2);

    test.send_picture_in_picture(tab, PictureInPictureEvent::Close);
    assert_eq!(cx.windows().len(), 1);
    assert!(
        !test
            .cx
            .update(|_, cx| { picture_in_picture::PictureInPicture::has_window(WINDOW_TAB, cx) })
    );
}

#[gpui::test]
fn back_to_tab_shows_the_tab_of_the_video(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let video_tab = test.tabs()[0];
    assert_ne!(test.active_tab(), video_tab);
    test.open_picture_in_picture(video_tab);
    test.send_picture_in_picture(video_tab, PictureInPictureEvent::BackToTab);
    assert_eq!(test.active_tab(), video_tab);
}

#[gpui::test]
fn the_speed_button_opens_into_a_menu_of_the_speeds(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let mut window = test.open_picture_in_picture(tab);
    assert!(window.debug_bounds("picture-in-picture-speed").is_none());

    move_pointer(&mut window, point(px(200.), px(100.)));
    let button = window
        .debug_bounds("picture-in-picture-speed")
        .expect("the controls show while the pointer moves over the window");
    assert!(
        window
            .debug_bounds("picture-in-picture-speed-menu")
            .is_none()
    );

    move_pointer(&mut window, button.center());
    let menu = window
        .debug_bounds("picture-in-picture-speed-menu")
        .expect("the menu opens over the speed button");
    // The menu fades in over the button.
    assert!(window.debug_bounds("picture-in-picture-speed").is_some());
    test.wait(Duration::from_millis(200));
    assert!(window.debug_bounds("picture-in-picture-speed").is_none());
    assert!(menu.top() < button.top());
    let normal = window
        .debug_bounds("picture-in-picture-speed-selected")
        .expect("the menu marks the current speed");
    let faster = window
        .debug_bounds("picture-in-picture-speed-1.5×")
        .expect("the menu offers the other speeds");
    assert!(faster.top() < normal.top());

    window.simulate_click(faster.center(), Modifiers::default());
    window.run_until_parked_with_frame();
    let scripts = test.scripts_run_on(tab);
    assert_eq!(scripts.len(), 1);
    assert!(scripts[0].contains("video.playbackRate = 1.5;"));
    assert_eq!(
        window.debug_bounds("picture-in-picture-speed-selected"),
        Some(faster)
    );
    assert!(window.debug_bounds("picture-in-picture-speed-1×").is_some());

    // The controls stay while the pointer rests on the menu.
    test.wait(Duration::from_secs(3));
    assert!(
        window
            .debug_bounds("picture-in-picture-speed-menu")
            .is_some()
    );

    move_pointer(&mut window, point(px(100.), px(100.)));
    test.wait(Duration::from_millis(500));
    assert!(
        window
            .debug_bounds("picture-in-picture-speed-menu")
            .is_none()
    );
    assert!(window.debug_bounds("picture-in-picture-speed").is_some());

    test.wait(Duration::from_secs(3));
    assert!(window.debug_bounds("picture-in-picture-speed").is_none());
}

#[gpui::test]
fn the_volume_slider_shows_over_the_mute_button(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let mut window = test.open_picture_in_picture(tab);
    let viewport = window.update(|window, _| window.viewport_size());

    move_pointer(&mut window, point(px(200.), px(100.)));
    assert!(window.debug_bounds("picture-in-picture-volume").is_none());

    let mute_button = point(viewport.width - px(23.), viewport.height - px(23.));
    move_pointer(&mut window, mute_button);
    assert!(window.debug_bounds("picture-in-picture-volume").is_some());

    move_pointer(&mut window, point(px(200.), px(100.)));
    test.wait(Duration::from_millis(500));
    assert!(window.debug_bounds("picture-in-picture-volume").is_none());
}
