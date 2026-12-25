use super::{
    selection::{HANDLE_SIZE, cursor_regions},
    *,
};

const ACTIONS_GAP: f32 = 8.;

const ACTIONS_HEIGHT: f32 = 40.;

/// The code assumes this width for the row of buttons, to keep the row inside the page.
const ACTIONS_WIDTH: f32 = 240.;

const PREVIEW_MARGIN: f32 = 24.;

const MAX_FULL_PAGE_PREVIEW_WIDTH: f32 = 960.;

impl Browser {
    pub(in crate::browser) fn render_screenshot_button(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        crate::browser::toolbar_button(
            "screenshot",
            IconName::Camera,
            self.can_take_screenshot(),
            theme,
        )
        .when(self.is_taking_screenshot(), |this| this.bg(theme.hover))
        .tooltip(|window, cx| {
            gpui_component::tooltip::Tooltip::new("Take Screenshot").build(window, cx)
        })
        .on_click(cx.listener(|this, _, window, cx| this.toggle_screenshot(window, cx)))
        .into_any_element()
    }

    pub(in crate::browser) fn render_screenshot(
        &self,
        tab: TabId,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screenshot = self
            .screenshot
            .as_ref()
            .filter(|screenshot| screenshot.tab == tab)?;
        let bounds = screenshot.bounds.clone();
        let area = bounds.get().size;
        let selecting = matches!(screenshot.stage, Stage::Selecting { .. });
        let drag_cursor = match &screenshot.stage {
            Stage::Selecting {
                drag: Some(drag), ..
            } => Some(drag.cursor()),
            _ => None,
        };
        let browser = cx.entity().downgrade();

        let overlay = div()
            .id("screenshot")
            .debug_selector(|| "screenshot".into())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .occlude()
            .track_focus(&screenshot.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_screenshot(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                canvas(
                    move |area, _, _| bounds.set(area),
                    move |_, _, window, _| {
                        if !selecting {
                            return;
                        }
                        // Set the cursor for the whole window. So the cursor of a drag stays when the pointer leaves
                        // the page.
                        if let Some(cursor) = drag_cursor {
                            window.set_window_cursor_style(cursor);
                        }
                        // Listen on the whole window. So a drag follows the pointer anywhere, and it ends where the
                        // user releases the button.
                        let moved = browser.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            moved
                                .update(cx, |this, cx| match event.pressed_button {
                                    Some(MouseButton::Left) => {
                                        this.drag_on_screenshot(event.position, cx)
                                    }
                                    Some(_) => {}
                                    None => this.hover_on_screenshot(event.position, cx),
                                })
                                .ok();
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                                browser
                                    .update(cx, |this, cx| this.release_on_screenshot(cx))
                                    .ok();
                            }
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );

        let overlay = match &screenshot.stage {
            Stage::Capturing => overlay,
            Stage::Selecting {
                still,
                selection,
                drag,
                hover,
            } => overlay
                .cursor(CursorStyle::Crosshair)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.press_on_screenshot(event.position, cx)
                    }),
                )
                .child(still_image(still))
                .children(shade_around(selection.or(hover.element)))
                .children(
                    hover
                        .element
                        .filter(|_| selection.is_none())
                        .map(|element| render_element_highlight(element, theme)),
                )
                .children(selection.map(|selection| render_selection(selection, theme)))
                .children(
                    selection
                        .filter(|_| drag.is_none())
                        .map(render_cursor_regions),
                )
                .when(selection.is_none() && drag.is_none(), |this| {
                    this.when(hover.element.is_none(), |this| {
                        this.child(hint(
                            "Drag or click on the page to select an area. Press Esc to cancel.",
                            theme,
                        ))
                    })
                    .child(self.render_screenshot_kinds(theme, cx))
                })
                .when_some(selection.filter(|_| drag.is_none()), |this, selection| {
                    let below = selection.bottom() + px(ACTIONS_GAP);
                    let top = if below + px(ACTIONS_HEIGHT) <= area.height {
                        below
                    } else {
                        (selection.bottom() - px(ACTIONS_GAP + ACTIONS_HEIGHT)).max(px(0.))
                    };
                    let right = (area.width - selection.right())
                        .min(area.width - px(ACTIONS_WIDTH))
                        .max(px(0.));
                    this.child(
                        self.render_screenshot_actions(theme, cx)
                            .absolute()
                            .top(top)
                            .right(right),
                    )
                }),
            Stage::CapturingFullPage { still } => overlay
                .child(still_image(still))
                .children(shade_around(None))
                .child(hint("Taking a screenshot of the whole page\u{2026}", theme)),
            Stage::Preview { picture, full_page } => {
                let available_width = (area.width - px(2. * PREVIEW_MARGIN)).max(px(0.));
                let available_height =
                    (area.height - px(3. * PREVIEW_MARGIN + ACTIONS_HEIGHT)).max(px(0.));
                let aspect = picture.pixels.width as f32 / picture.pixels.height as f32;
                // A picture of the visible part fits whole. A picture of the whole page fits only in width, and the
                // user scrolls through it.
                let width = if *full_page {
                    available_width.min(px(MAX_FULL_PAGE_PREVIEW_WIDTH))
                } else {
                    available_width.min(available_height * aspect)
                };
                overlay
                    .bg(hsla(0., 0., 0., 0.6))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(PREVIEW_MARGIN))
                    .p(px(PREVIEW_MARGIN))
                    .child(
                        div()
                            .w(width)
                            .flex()
                            .justify_end()
                            .child(self.render_screenshot_actions(theme, cx)),
                    )
                    .child(
                        div()
                            .id("screenshot-preview")
                            .debug_selector(|| "screenshot-preview".into())
                            .flex_none()
                            .w(width)
                            .max_h(available_height)
                            .overflow_y_scroll()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .shadow_lg()
                            .child(img(picture.image.clone()).w(width).h(width / aspect)),
                    )
            }
        };
        Some(overlay.into_any_element())
    }

    fn render_screenshot_kinds(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = |id: &'static str, icon: IconName, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .w(px(112.))
                .h(px(84.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .rounded_lg()
                .bg(theme.field)
                .border_1()
                .border_color(theme.border)
                .text_color(theme.text)
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .hover(|this| this.border_color(theme.accent).bg(theme.hover))
                .child(Icon::new(icon).size(px(28.)))
                .child(label)
        };
        div()
            .absolute()
            .top_3()
            .right_3()
            .flex()
            .gap_2()
            .p_2()
            .rounded_xl()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .cursor_default()
            // Keep a press on the panel from starting a selection, and a move on it from highlighting what is below.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                this.leave_screenshot(cx);
                cx.stop_propagation();
            }))
            .child(
                kind(
                    "screenshot-visible",
                    IconName::SquareDashed,
                    "Select visible",
                )
                .on_click(cx.listener(|this, _, _, cx| this.save_visible_screenshot(cx))),
            )
            .child(
                kind(
                    "screenshot-full-page",
                    IconName::ScrollText,
                    "Select full page",
                )
                .on_click(cx.listener(|this, _, _, cx| this.save_full_page_screenshot(cx))),
            )
    }

    fn render_screenshot_actions(&self, theme: Theme, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .h(px(ACTIONS_HEIGHT))
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new("screenshot-cancel")
                    .debug_selector(|| "screenshot-cancel".into())
                    .icon(IconName::X)
                    .ghost()
                    .tooltip("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| this.close_screenshot(window, cx))),
            )
            .child(
                Button::new("screenshot-copy")
                    .debug_selector(|| "screenshot-copy".into())
                    .icon(IconName::Copy)
                    .label("Copy")
                    .on_click(cx.listener(|this, _, window, cx| this.copy_screenshot(window, cx))),
            )
            .child(
                Button::new("screenshot-download")
                    .debug_selector(|| "screenshot-download".into())
                    .icon(IconName::Download)
                    .label("Download")
                    .primary()
                    .on_click(
                        cx.listener(|this, _, window, cx| this.download_screenshot(window, cx)),
                    ),
            )
    }
}

fn shade() -> Hsla {
    hsla(0., 0., 0., 0.45)
}

fn still_image(still: &Picture) -> impl IntoElement {
    img(still.image.clone())
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

fn shade_around(selection: Option<Bounds<Pixels>>) -> Vec<AnyElement> {
    let Some(selection) = selection else {
        return vec![
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(shade())
                .into_any_element(),
        ];
    };
    vec![
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(selection.top())
            .bg(shade())
            .into_any_element(),
        div()
            .absolute()
            .top(selection.bottom())
            .left_0()
            .right_0()
            .bottom_0()
            .bg(shade())
            .into_any_element(),
        div()
            .absolute()
            .top(selection.top())
            .left_0()
            .w(selection.left())
            .h(selection.size.height)
            .bg(shade())
            .into_any_element(),
        div()
            .absolute()
            .top(selection.top())
            .left(selection.right())
            .right_0()
            .h(selection.size.height)
            .bg(shade())
            .into_any_element(),
    ]
}

fn render_element_highlight(element: Bounds<Pixels>, theme: Theme) -> AnyElement {
    div()
        .debug_selector(|| "screenshot-element".into())
        .absolute()
        .left(element.origin.x)
        .top(element.origin.y)
        .w(element.size.width)
        .h(element.size.height)
        .border_2()
        .border_color(theme.accent)
        .into_any_element()
}

fn render_selection(selection: Bounds<Pixels>, theme: Theme) -> AnyElement {
    let Bounds { origin, size: area } = selection;
    let handle = |id: &'static str, x: Pixels, y: Pixels| {
        div()
            .id(id)
            .debug_selector(move || id.into())
            .absolute()
            .left(x - px(HANDLE_SIZE / 2.))
            .top(y - px(HANDLE_SIZE / 2.))
            .size(px(HANDLE_SIZE))
            .rounded_full()
            .bg(gpui::white())
            .border_1()
            .border_color(hsla(0., 0., 0., 0.4))
    };
    let (middle_x, middle_y) = (area.width / 2., area.height / 2.);
    let shows_size = area.width >= px(72.) && area.height >= px(28.);
    div()
        .id("screenshot-selection")
        .debug_selector(|| "screenshot-selection".into())
        .absolute()
        .left(origin.x)
        .top(origin.y)
        .w(area.width)
        .h(area.height)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .border_1()
                .border_color(hsla(0., 0., 0., 0.35))
                .child(
                    div()
                        .size_full()
                        .border_1()
                        .border_dashed()
                        .border_color(gpui::white()),
                ),
        )
        .when(shows_size, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("screenshot-size")
                            .debug_selector(|| "screenshot-size".into())
                            .px_1p5()
                            .py_0p5()
                            .rounded_md()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .text_color(theme.text)
                            .text_size(px(11.))
                            .child(format!(
                                "{} \u{d7} {}",
                                f32::from(area.width).round(),
                                f32::from(area.height).round()
                            )),
                    ),
            )
        })
        .child(handle("screenshot-handle-top-left", px(0.), px(0.)))
        .child(handle("screenshot-handle-top", middle_x, px(0.)))
        .child(handle("screenshot-handle-top-right", area.width, px(0.)))
        .child(handle("screenshot-handle-right", area.width, middle_y))
        .child(handle(
            "screenshot-handle-bottom-right",
            area.width,
            area.height,
        ))
        .child(handle("screenshot-handle-bottom", middle_x, area.height))
        .child(handle("screenshot-handle-bottom-left", px(0.), area.height))
        .child(handle("screenshot-handle-left", px(0.), middle_y))
        .into_any_element()
}

/// The regions only set the cursor. They let a press through to the screenshot, and [`grab`] decides what the press
/// takes hold of.
fn render_cursor_regions(selection: Bounds<Pixels>) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .children(
            cursor_regions(selection)
                .into_iter()
                .map(|(region, cursor)| {
                    div()
                        .absolute()
                        .left(region.origin.x)
                        .top(region.origin.y)
                        .w(region.size.width)
                        .h(region.size.height)
                        .cursor(cursor)
                }),
        )
        .into_any_element()
}

fn hint(text: &'static str, theme: Theme) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("screenshot-hint")
                .debug_selector(|| "screenshot-hint".into())
                .px_4()
                .py_2()
                .rounded_lg()
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .text_color(theme.text)
                .child(text),
        )
}
