//! A picture-in-picture window floats above the other windows and shows the video of a tab's page. Ladybird makes a page
//! for the window, sizes the window to the video and draws the window's controls over its page. The window shows that
//! page as a browser window shows a tab, and sends it the window's input and size.

use std::{cell::RefCell, num::NonZeroU32, rc::Rc, sync::Arc, time::Duration};

use futures::StreamExt as _;
use gpui::{
    Animation, AnimationExt as _, App, AppContext as _, Bounds, Context, Div, Entity, FocusHandle,
    Global, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, RenderImage, SharedString, Size,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, anchored, deferred, div, ease_in_out, point,
    prelude::FluentBuilder as _, px, rgba,
};
use gpui_component::slider::{Slider, SliderEvent, SliderState};

use crate::{
    browser::render_image,
    engine::{
        Engine, EngineEvent, PageCursor, PictureInPictureChange, PictureInPictureEvent,
        PictureInPictureSize, TabId,
    },
    floating_window,
    hub::Hub,
    page::{PageContents, PageFrame, PageSizing, PageState, page, page_size_tracker},
    page_view::{PageView, PageViewKind},
};

/// In points, between a new window and the edges of its screen.
const SCREEN_EDGE_MARGIN: f32 = 16.;
/// In points. A press that the page does not claim moves the window once the pointer moves this far.
const WINDOW_DRAG_DISTANCE: f32 = 4.;
/// The browser's tooltips wait as long, as AppKit's do.
const TOOLTIP_DELAY: Duration = Duration::from_millis(700);
/// The speeds that the speed menu offers, from the slowest at its bottom to the fastest at its top.
const PLAYBACK_RATES: [f64; 7] = [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.];
/// Ladybird hides its own controls a moment after the pointer stops. These stay a little longer, to be reached.
const CONTROLS_HIDE_DELAY: Duration = Duration::from_secs(2);
/// Calls a function with the video that plays in the window. The video is in the owner's page, or in a frame of the
/// page's origin.
const WITH_VIDEO: &str = "(apply => {
    const find = document => {
        if (document.pictureInPictureElement) return document.pictureInPictureElement;
        for (const frame of document.querySelectorAll('iframe')) {
            try {
                const video = frame.contentDocument && find(frame.contentDocument);
                if (video) return video;
            } catch {}
        }
        return null;
    };
    const video = find(document);
    if (video) apply(video);
})";

/// Where the native page view shows the page, it moves the window itself. Elsewhere the window does, from the press of
/// the primary button, once the page handled the press without claiming it, as its media controls do to scrub.
#[derive(Clone, Copy, PartialEq)]
enum Press {
    Unknown(Point<Pixels>),
    ClaimedByPage,
    MovesWindow(Point<Pixels>),
}

/// The windows by the tabs of their pages. A window that is still opening has no handle yet.
#[derive(Default)]
struct Windows(Vec<(TabId, Option<WindowHandle<PictureInPicture>>)>);

impl Global for Windows {}

pub struct PictureInPicture {
    tab: TabId,
    engine: Engine,
    layer: Option<NonZeroU32>,
    /// Only where the page shows in a remote layer.
    page_view: Option<PageView>,
    page_state: Rc<RefCell<PageState>>,
    page_focus: FocusHandle,
    /// Where the frames are copied, the page's last frame and its scale factor.
    frame: Option<(Arc<RenderImage>, f32)>,
    cursor: PageCursor,
    press: Option<Press>,
    owner_tab: TabId,
    playback_rate: f64,
    tooltip: Option<Tooltip>,
    volume: Entity<SliderState>,
    /// Lazybird's controls show, as Ladybird's do, while the pointer moves over the window.
    controls_shown: bool,
    _hide_controls: Option<Task<()>>,
    /// The volume slider shows while the pointer is over Ladybird's mute button or over the slider.
    volume_shown: bool,
    _hide_volume: Option<Task<()>>,
    /// The speed button opens into a menu of all the speeds while the pointer is over it, and stays open while the
    /// pointer is over the menu.
    speed_menu_shown: bool,
    _hide_speed_menu: Option<Task<()>>,
    /// Counts the menu's openings and closings, each of which crossfades the menu and the button.
    speed_menu_fades: usize,
    /// While the menu and the button crossfade, both show.
    _speed_menu_fading: Option<Task<()>>,
    window_size: Size<Pixels>,
    _pointer_listener: Option<Task<()>>,
    _volume_changes: Subscription,
}

/// A tooltip of the controls that Ladybird draws over the page, which shows once the pointer rests on them.
struct Tooltip {
    /// In device pixels of the page.
    position: (f32, f32),
    text: SharedString,
    shown: bool,
    _timer: Task<()>,
}

impl PictureInPicture {
    pub fn dispatch(change: PictureInPictureChange, cx: &mut App) {
        let PictureInPictureChange {
            tab,
            owner_tab,
            event,
        } = change;
        match event {
            PictureInPictureEvent::Open { size, layer } => open(tab, owner_tab, size, layer, cx),
            PictureInPictureEvent::BackToTab => Hub::show_tab(owner_tab, cx),
            PictureInPictureEvent::Close => {
                if let Some(handle) = forget(tab, cx) {
                    handle
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
            }
            event => {
                if let Some(handle) = handle_of(tab, cx) {
                    handle
                        .update(cx, |this, window, cx| this.handle_event(event, window, cx))
                        .ok();
                }
            }
        }
    }

    pub fn has_window(tab: TabId, cx: &App) -> bool {
        cx.try_global::<Windows>()
            .is_some_and(|windows| windows.0.iter().any(|(window_tab, _)| *window_tab == tab))
    }

    /// The events of the window's page, which come as the events of a tab.
    pub fn send_tab_event(tab: TabId, event: EngineEvent, cx: &mut App) {
        match handle_of(tab, cx) {
            Some(handle) => {
                handle
                    .update(cx, |this, window, cx| {
                        this.handle_tab_event(event, window, cx)
                    })
                    .ok();
            }
            // The engine keeps a frame until the shell takes it.
            None => {
                if let (EngineEvent::FrameReady(tab), Some(engine)) =
                    (&event, Hub::global(cx).engine())
                {
                    engine.take_frame(*tab);
                }
            }
        }
    }

    fn new(
        tab: TabId,
        owner_tab: TabId,
        engine: Engine,
        layer: Option<NonZeroU32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        window.on_window_should_close(cx, {
            let engine = engine.clone();
            move |_, cx| {
                engine.close_picture_in_picture(tab);
                forget(tab, cx);
                true
            }
        });
        let volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(100.)
        });
        let volume_changes = cx.subscribe(&volume, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            this.set_volume(value.start() / 100.);
            cx.notify();
        });
        let mut this = Self {
            tab,
            engine,
            layer: None,
            page_view: None,
            page_state: Rc::default(),
            page_focus: cx.focus_handle(),
            frame: None,
            cursor: PageCursor::default(),
            press: None,
            owner_tab,
            playback_rate: 1.,
            tooltip: None,
            volume,
            controls_shown: false,
            _hide_controls: None,
            volume_shown: false,
            _hide_volume: None,
            speed_menu_shown: false,
            _hide_speed_menu: None,
            speed_menu_fades: 0,
            _speed_menu_fading: None,
            window_size: Size::default(),
            _pointer_listener: None,
            _volume_changes: volume_changes,
        };
        this.set_layer(layer, window, cx);
        this
    }

    fn set_layer(
        &mut self,
        layer: Option<NonZeroU32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layer = layer;
        // A test has no Compositor, and must not make AppKit views.
        if layer.is_some()
            && self.page_view.is_none()
            && !cx.is_test()
            && crate::page_view::AVAILABLE
        {
            self.page_view = PageView::new_of_kind(
                self.engine.clone(),
                PageViewKind::PictureInPicture,
                window,
                cx,
            )
            .inspect_err(|error| log::error!("Unable to create the page view: {error:#}"))
            .ok()
            .inspect(|page_view| {
                page_view.set_tab(Some(self.tab));
                page_view.set_background(gpui::black(), cx);
                page_view.set_cursor(&self.cursor);
            });
            // The native view takes the pointer's moves, which GPUI then never hears of.
            if let Some(page_view) = &self.page_view {
                let (sender, mut receiver) = futures::channel::mpsc::unbounded();
                page_view.set_pointer_listener(move |position| {
                    sender.unbounded_send(position).ok();
                });
                self._pointer_listener = Some(cx.spawn(async move |this, cx| {
                    while let Some(position) = receiver.next().await {
                        if this
                            .update(cx, |this, cx| this.pointer_moved(position, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
            }
        }
        if let Some(page_view) = &self.page_view {
            page_view.set_remote_layer(layer);
        }
    }

    fn handle_event(
        &mut self,
        event: PictureInPictureEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PictureInPictureEvent::Resize(size) => resize(size, window, cx),
            PictureInPictureEvent::LayerChanged(layer) => {
                self.set_layer(layer, window, cx);
                cx.notify();
            }
            PictureInPictureEvent::PressHandled { page_claimed_press } => {
                if let Some(page_view) = &self.page_view {
                    page_view.page_handled_press(page_claimed_press);
                }
                if let Some(Press::Unknown(start)) = self.press {
                    self.press = Some(if page_claimed_press {
                        Press::ClaimedByPage
                    } else {
                        Press::MovesWindow(start)
                    });
                }
            }
            PictureInPictureEvent::Open { .. }
            | PictureInPictureEvent::BackToTab
            | PictureInPictureEvent::Close => {}
        }
    }

    fn handle_tab_event(
        &mut self,
        event: EngineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EngineEvent::FrameReady(tab) => {
                let Some(frame) = self.engine.take_frame(tab) else {
                    return;
                };
                if self.shows_remote_layer() {
                    return;
                }
                let scale_factor = frame.device_pixel_ratio;
                let Some(image) = render_image(frame) else {
                    return;
                };
                crate::frame_times::accepted_by_window(tab);
                // Each frame is a separate texture. So drop the old texture when the next frame replaces it.
                if let Some((previous, _)) = self.frame.replace((image, scale_factor)) {
                    cx.drop_image(previous, Some(window));
                }
                cx.notify();
            }
            EngineEvent::TooltipChanged { position, text, .. } => {
                self.tooltip_changed(position, text, window, cx)
            }
            EngineEvent::CursorChanged(_, cursor) => {
                if let Some(page_view) = &self.page_view {
                    page_view.set_cursor(&cursor);
                }
                self.cursor = cursor;
                cx.notify();
            }
            _ => {}
        }
    }

    fn tooltip_changed(
        &mut self,
        position: (f32, f32),
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = text else {
            self.tooltip = None;
            cx.notify();
            return;
        };
        // The tooltip stays in place while the pointer moves within the control.
        if self
            .tooltip
            .as_ref()
            .is_some_and(|tooltip| tooltip.text.as_ref() == text)
        {
            return;
        }
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(TOOLTIP_DELAY).await;
            this.update(cx, |this, cx| {
                if let Some(tooltip) = &mut this.tooltip {
                    tooltip.shown = true;
                }
                cx.notify();
            })
            .ok();
        });
        self.tooltip = Some(Tooltip {
            position,
            text: text.into(),
            shown: false,
            _timer: timer,
        });
    }

    /// `position` is `None` when the pointer left the window.
    fn pointer_moved(&mut self, position: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some(position) = position else {
            self._hide_controls = None;
            self._hide_volume = None;
            self._hide_speed_menu = None;
            self._speed_menu_fading = None;
            if std::mem::take(&mut self.controls_shown)
                | std::mem::take(&mut self.volume_shown)
                | std::mem::take(&mut self.speed_menu_shown)
            {
                cx.notify();
            }
            return;
        };
        if !std::mem::replace(&mut self.controls_shown, true) {
            cx.notify();
        }
        self._hide_controls = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CONTROLS_HIDE_DELAY).await;
            this.update(cx, |this, cx| {
                // The pointer can rest on the speed menu while choosing.
                if !this.speed_menu_shown {
                    this.controls_shown = false;
                    cx.notify();
                }
            })
            .ok();
        }));
        if volume_bounds(self.window_size).contains(&position) {
            self._hide_volume = None;
            if !std::mem::replace(&mut self.volume_shown, true) {
                cx.notify();
            }
        } else if self.volume_shown && self._hide_volume.is_none() {
            self._hide_volume = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(VOLUME_HIDE_DELAY).await;
                this.update(cx, |this, cx| {
                    this.volume_shown = false;
                    this._hide_volume = None;
                    cx.notify();
                })
                .ok();
            }));
        }
        let (menu, _) = speed_menu_layout(self.window_size);
        let over_speed = if self.speed_menu_shown {
            menu.contains(&position)
        } else {
            self.controls_shown && speed_button_bounds(self.window_size).contains(&position)
        };
        if over_speed {
            self._hide_speed_menu = None;
            if !self.speed_menu_shown {
                self.show_speed_menu(true, cx);
            }
        } else if self.speed_menu_shown && self._hide_speed_menu.is_none() {
            self._hide_speed_menu = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SPEED_MENU_HIDE_DELAY).await;
                this.update(cx, |this, cx| {
                    this._hide_speed_menu = None;
                    this.show_speed_menu(false, cx);
                })
                .ok();
            }));
        }
    }

    fn show_speed_menu(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.speed_menu_shown = shown;
        self.speed_menu_fades += 1;
        self._speed_menu_fading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SPEED_MENU_FADE).await;
            this.update(cx, |this, cx| {
                this._speed_menu_fading = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn apply_to_video(&self, statement: &str) {
        self.engine.run_script(
            self.owner_tab,
            &format!("{WITH_VIDEO}(video => {{ {statement} }})"),
        );
    }

    fn set_playback_rate(&mut self, rate: f64, cx: &mut Context<Self>) {
        self.playback_rate = rate;
        self.apply_to_video(&format!("video.playbackRate = {};", self.playback_rate));
        cx.notify();
    }

    fn set_volume(&mut self, volume: f32) {
        self.apply_to_video(&format!("video.volume = {volume}; video.muted = false;"));
    }

    fn render_tooltip(&self, window: &Window) -> Option<impl IntoElement> {
        let tooltip = self.tooltip.as_ref().filter(|tooltip| tooltip.shown)?;
        let scale_factor = window.scale_factor();
        let position = point(
            px(tooltip.position.0 / scale_factor),
            px(tooltip.position.1 / scale_factor),
        );
        Some(
            deferred(
                anchored()
                    // Under the pointer, clear of the cursor's arrow.
                    .position(position + point(px(4.), px(20.)))
                    .snap_to_window_with_margin(px(4.))
                    .child(
                        div()
                            .debug_selector(|| "tooltip".into())
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgba(0x1e1e1ef2))
                            .border_1()
                            .border_color(rgba(0xffffff33))
                            .text_color(gpui::white())
                            .font_family(".SystemUIFont")
                            .text_size(px(12.))
                            .whitespace_nowrap()
                            .child(tooltip.text.clone()),
                    ),
            )
            .with_priority(1),
        )
    }

    /// Over Ladybird's control bar, which has no room for them: the speed above the video's duration, and the volume
    /// above the mute button.
    fn render_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let volume = volume_bounds(self.window_size);
        let menu_shown = self.speed_menu_shown;
        let fading = self._speed_menu_fading.is_some();
        let fade = || Animation::new(SPEED_MENU_FADE).with_easing(ease_in_out);
        let panel = |this: Div| {
            this.rounded_full()
                .bg(rgba(0x000000a6))
                .text_color(gpui::white())
                .font_family(".SystemUIFont")
                .text_size(px(13.))
                // A press on the controls neither reaches the page nor moves the window.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .when(self.controls_shown && (!menu_shown || fading), |this| {
                let button = speed_button_bounds(self.window_size);
                this.child(
                    panel(div())
                        .debug_selector(|| "picture-in-picture-speed".into())
                        .absolute()
                        .left(button.origin.x)
                        .top(button.origin.y)
                        .w(button.size.width)
                        .h(button.size.height)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(speed_label(self.playback_rate))
                        .with_animation(
                            ("speed-button-fade", self.speed_menu_fades),
                            fade(),
                            move |this, delta| {
                                this.opacity(if menu_shown { 1. - delta } else { delta })
                            },
                        ),
                )
            })
            .when(self.controls_shown && (menu_shown || fading), |this| {
                this.child(self.render_speed_menu(cx).with_animation(
                    ("speed-menu-fade", self.speed_menu_fades),
                    fade(),
                    move |this, delta| this.opacity(if menu_shown { delta } else { 1. - delta }),
                ))
            })
            .when(self.volume_shown, |this| {
                this.child(
                    panel(div())
                        .debug_selector(|| "picture-in-picture-volume".into())
                        .absolute()
                        .left(volume.origin.x)
                        .top(volume.origin.y)
                        .w(volume.size.width)
                        .h(VOLUME_SLIDER_HEIGHT)
                        // The thumb reaches half its size past the ends of the track.
                        .py(px(14.))
                        .flex()
                        .justify_center()
                        .child(
                            Slider::new(&self.volume)
                                .vertical()
                                .h_full()
                                .accessibility_label("Volume"),
                        ),
                )
            })
    }

    fn render_speed_menu(&self, cx: &mut Context<Self>) -> Div {
        let (menu, row_height) = speed_menu_layout(self.window_size);
        div()
            .debug_selector(|| "picture-in-picture-speed-menu".into())
            .absolute()
            .left(menu.origin.x)
            .top(menu.origin.y)
            .w(menu.size.width)
            .h(menu.size.height)
            .p(SPEED_MENU_PADDING)
            .flex()
            .flex_col()
            .rounded(SPEED_BUTTON_HEIGHT / 2.)
            .bg(rgba(0x000000d9))
            .text_color(gpui::white())
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(PLAYBACK_RATES.iter().rev().map(|&rate| {
                let label = speed_label(rate);
                let selected = rate == self.playback_rate;
                let selector: SharedString = if selected {
                    "picture-in-picture-speed-selected".into()
                } else {
                    format!("picture-in-picture-speed-{label}").into()
                };
                div()
                    .id(SharedString::from(format!("speed-{label}")))
                    .debug_selector(move || selector.to_string())
                    .h(row_height)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(row_height / 2.)
                    .when(selected, |this| {
                        this.bg(rgba(0xffffff40))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!selected, |this| {
                        this.hover(|style| style.bg(rgba(0xffffff1f)))
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_playback_rate(rate, cx)))
            }))
    }

    fn move_window_with_press(&mut self, event: &MouseMoveEvent, window: &mut Window) {
        let Some(Press::MovesWindow(start)) = self.press else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.press = None;
            return;
        }
        let moved = event.position - start;
        if moved.x.as_f32().hypot(moved.y.as_f32()) < WINDOW_DRAG_DISTANCE {
            return;
        }
        self.press = None;
        self.page_state
            .borrow_mut()
            .cancel_press(&self.engine, self.tab);
        window.start_window_move();
    }

    fn shows_remote_layer(&self) -> bool {
        self.page_view.is_some() && self.layer.is_some()
    }
}

impl Render for PictureInPicture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window_size = window.viewport_size();
        let content = match &self.page_view {
            Some(page_view) if self.layer.is_some() => div()
                .size_full()
                .relative()
                .child(page_view.native_view())
                .child(page_size_tracker(
                    self.engine.clone(),
                    self.tab,
                    self.page_state.clone(),
                ))
                .into_any_element(),
            _ => page(
                self.engine.clone(),
                self.tab,
                PageContents {
                    frame: self.frame.as_ref().map(|(image, scale_factor)| PageFrame {
                        image: image.clone(),
                        scale_factor: *scale_factor,
                    }),
                    background: gpui::black(),
                },
                self.cursor.style(),
                self.page_state.clone(),
                self.page_focus.clone(),
                PageSizing::FillsElement,
            )
            .into_any_element(),
        };
        div()
            .id("picture-in-picture")
            .debug_selector(|| "picture-in-picture".into())
            .relative()
            .size_full()
            .bg(gpui::black())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.press = Some(Press::Unknown(event.position));
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.press = None),
            )
            // Where the frames are copied, GPUI hears of the pointer's moves.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.pointer_moved(Some(event.position), cx);
                this.move_window_with_press(event, window)
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.pointer_moved(None, cx);
                }
            }))
            .child(content)
            .child(self.render_controls(cx))
            .children(self.render_tooltip(window))
    }
}

/// Ladybird's control bar in a picture-in-picture window: a row of 22px with a padding of 12px, and the mute button at
/// its right end, after a gap of 10px from the duration.
const CONTROL_BAR_HEIGHT: Pixels = px(46.);
const MUTE_BUTTON_SIZE: Pixels = px(22.);
const CONTROL_BAR_PADDING: Pixels = px(12.);
const SPEED_RIGHT: Pixels = px(44.);
const SPEED_BOTTOM: Pixels = px(52.);
/// Wide enough for "1.75×", so the button keeps its size as the speed changes.
const SPEED_BUTTON_WIDTH: Pixels = px(52.);
const SPEED_BUTTON_HEIGHT: Pixels = px(24.);
const SPEED_MENU_PADDING: Pixels = px(3.);
const SPEED_MENU_MINIMUM_ROW_HEIGHT: Pixels = px(16.);
/// Between the speed menu and the top of the window.
const SPEED_MENU_TOP_MARGIN: Pixels = px(6.);
const SPEED_MENU_HIDE_DELAY: Duration = Duration::from_millis(300);
const SPEED_MENU_FADE: Duration = Duration::from_millis(150);
const VOLUME_SLIDER_HEIGHT: Pixels = px(108.);
const VOLUME_HIDE_DELAY: Duration = Duration::from_millis(400);

/// Where the volume slider shows, above Ladybird's mute button, and the button itself.
fn volume_bounds(window_size: Size<Pixels>) -> Bounds<Pixels> {
    let width = px(28.);
    let mute_center_x = window_size.width - CONTROL_BAR_PADDING - MUTE_BUTTON_SIZE / 2.;
    let top = window_size.height - CONTROL_BAR_HEIGHT - px(4.) - VOLUME_SLIDER_HEIGHT;
    Bounds::new(
        point(mute_center_x - width / 2., top),
        Size::new(width, window_size.height - CONTROL_BAR_PADDING - top),
    )
}

fn speed_label(rate: f64) -> String {
    if rate.fract() == 0. {
        format!("{rate:.0}×")
    } else {
        format!("{rate}×")
    }
}

/// Above the video's duration in Ladybird's control bar.
fn speed_button_bounds(window_size: Size<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(
            window_size.width - SPEED_RIGHT - SPEED_BUTTON_WIDTH,
            window_size.height - SPEED_BOTTOM - SPEED_BUTTON_HEIGHT,
        ),
        Size::new(SPEED_BUTTON_WIDTH, SPEED_BUTTON_HEIGHT),
    )
}

/// The menu grows up from the speed button, and the height of a row. In a short window it reaches down over the control
/// bar and its rows shrink, so that it still fits.
fn speed_menu_layout(window_size: Size<Pixels>) -> (Bounds<Pixels>, Pixels) {
    let rows = PLAYBACK_RATES.len() as f32;
    let padding = SPEED_MENU_PADDING.as_f32() * 2.;
    let height = window_size.height.as_f32();
    let mut bottom = SPEED_BOTTOM.as_f32();
    let mut row_height = SPEED_BUTTON_HEIGHT.as_f32();
    let room = |bottom: f32| height - bottom - SPEED_MENU_TOP_MARGIN.as_f32() - padding;
    if room(bottom) < rows * row_height {
        bottom = (height - SPEED_MENU_TOP_MARGIN.as_f32() - padding - rows * row_height)
            .max(CONTROL_BAR_PADDING.as_f32());
        row_height = (room(bottom) / rows).clamp(
            SPEED_MENU_MINIMUM_ROW_HEIGHT.as_f32(),
            SPEED_BUTTON_HEIGHT.as_f32(),
        );
    }
    let menu_height = rows * row_height + padding;
    let bounds = Bounds::new(
        point(
            window_size.width - SPEED_RIGHT - SPEED_BUTTON_WIDTH,
            px(height - bottom - menu_height),
        ),
        Size::new(SPEED_BUTTON_WIDTH, px(menu_height)),
    );
    (bounds, px(row_height))
}

pub(crate) fn handle_of(tab: TabId, cx: &App) -> Option<WindowHandle<PictureInPicture>> {
    cx.try_global::<Windows>()?
        .0
        .iter()
        .find(|(window_tab, _)| *window_tab == tab)
        .and_then(|(_, handle)| *handle)
}

/// Returns the window's handle, if it opened.
fn forget(tab: TabId, cx: &mut App) -> Option<WindowHandle<PictureInPicture>> {
    let windows = &mut cx.default_global::<Windows>().0;
    let index = windows
        .iter()
        .position(|(window_tab, _)| *window_tab == tab)?;
    windows.remove(index).1
}

/// The window opens in the bottom right corner of the screen of the video's tab.
fn open(
    tab: TabId,
    owner_tab: TabId,
    size: PictureInPictureSize,
    layer: Option<NonZeroU32>,
    cx: &mut App,
) {
    let Some(engine) = Hub::global(cx).engine() else {
        return;
    };
    cx.default_global::<Windows>().0.push((tab, None));

    let display = Hub::display_of_tab(owner_tab, cx)
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display());
    let window_size = gpui::size(px(size.size.width), px(size.size.height));
    let bounds = match &display {
        Some(display) => {
            let margin = px(SCREEN_EDGE_MARGIN);
            let corner = display.visible_bounds().bottom_right();
            Bounds::new(
                point(
                    corner.x - window_size.width - margin,
                    corner.y - window_size.height - margin,
                ),
                window_size,
            )
        }
        None => Bounds::centered(None, window_size, cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        // A pop-up floats above every window and on every space. On Linux it would be a window that the window manager
        // neither decorates nor moves, and on Windows one that the user cannot resize. So there it is a normal window.
        kind: if cfg!(target_os = "macos") {
            WindowKind::PopUp
        } else {
            WindowKind::Normal
        },
        is_resizable: true,
        is_minimizable: false,
        app_owns_titlebar_drag: true,
        window_min_size: Some(gpui::size(px(size.minimum.width), px(size.minimum.height))),
        display_id: display.map(|display| display.id()),
        app_id: Some(crate::APP_ID.into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, {
        let engine = engine.clone();
        move |window, cx| {
            floating_window::set_up(window);
            floating_window::set_size_limits(window, size.size, size.minimum, size.maximum);
            cx.new(|cx| PictureInPicture::new(tab, owner_tab, engine, layer, window, cx))
        }
    });
    cx.spawn(async move |cx| match opened.await {
        Ok(handle) => cx.update(|cx| {
            let windows = &mut cx.default_global::<Windows>().0;
            match windows
                .iter_mut()
                .find(|(window_tab, _)| *window_tab == tab)
            {
                Some((_, window)) => *window = Some(handle),
                // The engine closed the window while it opened.
                None => {
                    handle
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
            }
        }),
        Err(error) => {
            log::error!("Unable to open a picture-in-picture window: {error:#}");
            engine.close_picture_in_picture(tab);
            cx.update(|cx| forget(tab, cx));
        }
    })
    .detach();
}

/// The video changed its shape. The window stays in the corner of the screen that it is nearest.
fn resize(size: PictureInPictureSize, window: &mut Window, cx: &mut App) {
    floating_window::set_size_limits(window, size.size, size.minimum, size.maximum);
    let old = window.bounds();
    let new_size = gpui::size(px(size.size.width), px(size.size.height));
    if new_size == old.size {
        return;
    }
    let mut origin = old.origin;
    if let Some(display) = window.display(cx) {
        let screen = display.visible_bounds();
        if old.center().x > screen.center().x {
            origin.x = old.right() - new_size.width;
        }
        if old.center().y > screen.center().y {
            origin.y = old.bottom() - new_size.height;
        }
    }
    window.set_bounds(Bounds::new(origin, new_size), None);
}
