//! Screenshots work as they do in Firefox.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context as _, Result};
use gpui::{
    AnyElement, Bounds, ClipboardItem, ClipboardKind, Context, CursorStyle, DispatchPhase,
    FocusHandle, Hsla, Image, ImageFormat, ImageFrame, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, Window, canvas, div, hsla, img,
    point, prelude::*, px, size,
};
use gpui_component::{
    Icon,
    button::{Button, ButtonVariants as _},
};
use gpui_kit_assets::IconName;
use serde::Deserialize;

mod picture;
mod render;
mod selection;

use super::{Browser, EngineState, new_tab_page};
use crate::{
    engine::{Frame, TabId},
    hub::Hub,
    theme::Theme,
};

use picture::{Bitmap, Picture, file_name, save};
use selection::{Drag, MIN_SELECTION, bounds_between, grab};

const ELEMENT_SCRIPT: &str = include_str!("scripts/element_at_point.js");

/// The request ID tells the current screenshot apart from the screenshots that the user gave up on.
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

pub(super) struct Screenshot {
    tab: TabId,
    /// The ID of the last request to the engine. A picture with another ID is from a screenshot that the user gave up
    /// on.
    request: u64,
    stage: Stage,
    /// The screenshot takes the keyboard focus, so that Escape can close it.
    focus: FocusHandle,
    /// The bounds in the window at the last paint. The selection is relative to the origin of these bounds.
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

enum Stage {
    Capturing,
    Selecting {
        still: Picture,
        /// From the top left of the page.
        selection: Option<Bounds<Pixels>>,
        drag: Option<Drag>,
        hover: Hover,
    },
    /// The still shows while the engine takes the screenshot of the whole page.
    CapturingFullPage {
        still: Picture,
    },
    /// `full_page` is `false` when the picture is all of the still.
    Preview {
        picture: Picture,
        full_page: bool,
    },
}

/// The element of the page under the pointer, which a click selects.
#[derive(Default)]
struct Hover {
    /// `None` while the pointer is not on the page.
    pointer: Option<Point<Pixels>>,
    /// From the top left of the page.
    element: Option<Bounds<Pixels>>,
    /// The script that looks for the element, and the position it looks at. Only one runs at a time, so that they
    /// don't pile up in a slow page.
    lookup: Option<(u64, Point<Pixels>)>,
}

/// The sides of an element, as fractions of what the page shows.
#[derive(Deserialize)]
struct ElementSides {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl ElementSides {
    /// The page can change what the script returns, so the bounds are kept inside the area.
    fn bounds_in(&self, area: gpui::Size<Pixels>) -> Option<Bounds<Pixels>> {
        let corner =
            |x: f32, y: f32| point(area.width * x.clamp(0., 1.), area.height * y.clamp(0., 1.));
        let bounds =
            Bounds::from_corners(corner(self.left, self.top), corner(self.right, self.bottom));
        (bounds.size.width > px(0.) && bounds.size.height > px(0.)).then_some(bounds)
    }
}

impl Stage {
    fn into_images(self) -> Vec<Arc<RenderImage>> {
        match self {
            Self::Capturing => Vec::new(),
            Self::Selecting { still, .. } | Self::CapturingFullPage { still } => vec![still.image],
            Self::Preview { picture, .. } => vec![picture.image],
        }
    }
}

impl Browser {
    pub(super) fn can_take_screenshot(&self) -> bool {
        matches!(self.engine_state, EngineState::Running)
            && self.engine.is_some()
            && self
                .active_tab()
                .is_some_and(|tab| !tab.url.is_empty() && !new_tab_page::is_new_tab_page(&tab.url))
    }

    pub(super) fn is_taking_screenshot(&self) -> bool {
        self.screenshot.is_some()
    }

    pub(super) fn toggle_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screenshot.is_some() {
            self.close_screenshot(window, cx);
            return;
        }
        if !self.can_take_screenshot() {
            return;
        }
        let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) else {
            return;
        };
        let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
        engine.take_screenshot(tab, request, false);
        self.close_page_popup(cx);
        self.close_site_settings(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.screenshot = Some(Screenshot {
            tab,
            request,
            stage: Stage::Capturing,
            focus,
            bounds: Rc::default(),
        });
        cx.notify();
    }

    pub(super) fn close_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(screenshot) = self.screenshot.take() else {
            return;
        };
        // Each picture is a separate texture. The texture must go when the picture goes.
        for image in screenshot.stage.into_images() {
            cx.drop_image(image, Some(window));
        }
        if screenshot.focus.is_focused(window) {
            let focus = self.active_pane_focus();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    pub(super) fn close_screenshot_of(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .screenshot
            .as_ref()
            .is_some_and(|screenshot| screenshot.tab == tab)
        {
            self.close_screenshot(window, cx);
        }
    }

    pub(super) fn screenshot_taken(
        &mut self,
        tab: TabId,
        request: u64,
        image: Option<Frame>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(screenshot) = self
            .screenshot
            .as_mut()
            .filter(|screenshot| screenshot.tab == tab && screenshot.request == request)
        else {
            return;
        };
        let Some(picture) = image.and_then(Picture::new) else {
            self.close_screenshot(window, cx);
            self.show_notice("Unable to take a screenshot of the page", None, window, cx);
            return;
        };
        screenshot.stage = match std::mem::replace(&mut screenshot.stage, Stage::Capturing) {
            Stage::Capturing => Stage::Selecting {
                still: picture,
                selection: None,
                drag: None,
                hover: Hover::default(),
            },
            Stage::CapturingFullPage { still } => {
                cx.drop_image(still.image, Some(window));
                Stage::Preview {
                    picture,
                    full_page: true,
                }
            }
            stage @ (Stage::Selecting { .. } | Stage::Preview { .. }) => {
                cx.drop_image(picture.image, Some(window));
                stage
            }
        };
        cx.notify();
    }

    fn save_visible_screenshot(&mut self, cx: &mut Context<Self>) {
        let Some(screenshot) = &mut self.screenshot else {
            return;
        };
        if let Stage::Selecting { still, .. } =
            std::mem::replace(&mut screenshot.stage, Stage::Capturing)
        {
            screenshot.stage = Stage::Preview {
                picture: still,
                full_page: false,
            };
        }
        cx.notify();
    }

    fn save_full_page_screenshot(&mut self, cx: &mut Context<Self>) {
        let (Some(screenshot), Some(engine)) = (&mut self.screenshot, &self.engine) else {
            return;
        };
        if let Stage::Selecting { still, .. } =
            std::mem::replace(&mut screenshot.stage, Stage::Capturing)
        {
            screenshot.request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
            engine.take_screenshot(screenshot.tab, screenshot.request, true);
            screenshot.stage = Stage::CapturingFullPage { still };
        }
        cx.notify();
    }

    /// Converts a position in the window to a point from the top left of the screenshot. The point stays inside the
    /// screenshot.
    fn point_on_screenshot(&self, position: Point<Pixels>) -> Option<Point<Pixels>> {
        let bounds = self.screenshot.as_ref()?.bounds.get();
        let at = position - bounds.origin;
        Some(point(
            at.x.clamp(px(0.), bounds.size.width),
            at.y.clamp(px(0.), bounds.size.height),
        ))
    }

    fn hover_on_screenshot(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(Screenshot {
            stage:
                Stage::Selecting {
                    selection: None,
                    drag: None,
                    hover,
                    ..
                },
            bounds,
            ..
        }) = &mut self.screenshot
        else {
            return;
        };
        let bounds = bounds.get();
        if !bounds.contains(&position) {
            self.leave_screenshot(cx);
            return;
        }
        hover.pointer = Some(position - bounds.origin);
        self.look_up_element();
    }

    /// The pointer left the page, or is on the buttons above it.
    fn leave_screenshot(&mut self, cx: &mut Context<Self>) {
        if let Some(Screenshot {
            stage: Stage::Selecting { hover, .. },
            ..
        }) = &mut self.screenshot
        {
            hover.pointer = None;
            if hover.element.take().is_some() {
                cx.notify();
            }
        }
    }

    fn look_up_element(&mut self) {
        let (Some(screenshot), Some(engine)) = (&mut self.screenshot, &self.engine) else {
            return;
        };
        let Stage::Selecting { hover, .. } = &mut screenshot.stage else {
            return;
        };
        let (Some(pointer), None) = (hover.pointer, hover.lookup) else {
            return;
        };
        let area = screenshot.bounds.get().size;
        if area.width <= px(0.) || area.height <= px(0.) {
            return;
        }
        self.next_script_request += 1;
        hover.lookup = Some((self.next_script_request, pointer));
        let point = serde_json::json!({
            "x": pointer.x / area.width,
            "y": pointer.y / area.height,
        });
        engine.evaluate(
            screenshot.tab,
            self.next_script_request,
            &ELEMENT_SCRIPT.replace("__POINT__", &point.to_string()),
        );
    }

    /// Whether the result answers the search for the element under the pointer.
    pub(super) fn screenshot_element_result(
        &mut self,
        tab: TabId,
        request: u64,
        text: &Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Screenshot {
            tab: screenshot_tab,
            stage:
                Stage::Selecting {
                    selection,
                    drag,
                    hover,
                    ..
                },
            bounds,
            ..
        }) = &mut self.screenshot
        else {
            return false;
        };
        let Some((_, looked_at)) = hover
            .lookup
            .take_if(|(lookup, _)| *screenshot_tab == tab && *lookup == request)
        else {
            return false;
        };
        // While the button is down, the highlight stays, so that a click selects what the user saw.
        if selection.is_some() || drag.is_some() {
            return true;
        }
        let Some(pointer) = hover.pointer else {
            return true;
        };
        hover.element = text
            .as_deref()
            .and_then(|text| serde_json::from_str::<Option<ElementSides>>(text).ok())
            .flatten()
            .and_then(|sides| sides.bounds_in(bounds.get().size));
        if pointer != looked_at {
            self.look_up_element();
        }
        cx.notify();
        true
    }

    fn press_on_screenshot(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(at) = self.point_on_screenshot(position) else {
            return;
        };
        let Some(Screenshot {
            stage: Stage::Selecting {
                selection, drag, ..
            },
            ..
        }) = &mut self.screenshot
        else {
            return;
        };
        *drag = Some(match selection.and_then(|selection| grab(selection, at)) {
            Some(drag) => drag,
            None => {
                *selection = None;
                Drag::Select { anchor: at }
            }
        });
        cx.notify();
    }

    fn drag_on_screenshot(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(at) = self.point_on_screenshot(position) else {
            return;
        };
        let Some(Screenshot {
            stage:
                Stage::Selecting {
                    selection,
                    drag: Some(drag),
                    ..
                },
            bounds,
            ..
        }) = &mut self.screenshot
        else {
            return;
        };
        let area = bounds.get().size;
        match *drag {
            Drag::Select { anchor } => {
                let dragged = bounds_between(anchor, at);
                *selection = (dragged.size.width >= px(MIN_SELECTION)
                    || dragged.size.height >= px(MIN_SELECTION))
                .then_some(dragged);
            }
            Drag::Move { grab } => {
                if let Some(selection) = selection {
                    let max = point(
                        (area.width - selection.size.width).max(px(0.)),
                        (area.height - selection.size.height).max(px(0.)),
                    );
                    selection.origin = point(
                        (at.x - grab.x).clamp(px(0.), max.x),
                        (at.y - grab.y).clamp(px(0.), max.y),
                    );
                }
            }
            Drag::Resize { original, edges } => {
                let pick = |moves: bool, edge: Pixels, pointer: Pixels| {
                    if moves { pointer } else { edge }
                };
                *selection = Some(bounds_between(
                    point(
                        pick(edges.left, original.left(), at.x),
                        pick(edges.top, original.top(), at.y),
                    ),
                    point(
                        pick(edges.right, original.right(), at.x),
                        pick(edges.bottom, original.bottom(), at.y),
                    ),
                ));
            }
        }
        cx.notify();
    }

    fn release_on_screenshot(&mut self, cx: &mut Context<Self>) {
        let Some(Screenshot {
            stage:
                Stage::Selecting {
                    selection,
                    drag,
                    hover,
                    ..
                },
            ..
        }) = &mut self.screenshot
        else {
            return;
        };
        let Some(ended) = drag.take() else {
            return;
        };
        let element = hover.element.take();
        if let (Drag::Select { anchor }, None) = (ended, *selection) {
            *selection = element.filter(|element| element.contains(&anchor));
        } else if selection.is_some_and(|selection| {
            selection.size.width < px(MIN_SELECTION) || selection.size.height < px(MIN_SELECTION)
        }) {
            *selection = None;
        }
        cx.notify();
    }

    fn screenshot_pixels(&self) -> Option<Bitmap> {
        let screenshot = self.screenshot.as_ref()?;
        match &screenshot.stage {
            Stage::Selecting {
                still,
                selection: Some(selection),
                ..
            } => {
                let area = screenshot.bounds.get().size;
                let pixels = &still.pixels;
                if area.width <= px(0.) || area.height <= px(0.) {
                    return None;
                }
                let scale_x = pixels.width as f32 / f32::from(area.width);
                let scale_y = pixels.height as f32 / f32::from(area.height);
                let left =
                    ((f32::from(selection.left()) * scale_x).round() as u32).min(pixels.width);
                let top =
                    ((f32::from(selection.top()) * scale_y).round() as u32).min(pixels.height);
                let right =
                    ((f32::from(selection.right()) * scale_x).round() as u32).min(pixels.width);
                let bottom =
                    ((f32::from(selection.bottom()) * scale_y).round() as u32).min(pixels.height);
                (right > left && bottom > top)
                    .then(|| pixels.crop(left, top, right - left, bottom - top))
            }
            Stage::Preview { picture, .. } => Some(picture.pixels.clone()),
            Stage::Capturing | Stage::Selecting { .. } | Stage::CapturingFullPage { .. } => None,
        }
    }

    fn copy_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pixels) = self.screenshot_pixels() else {
            return;
        };
        self.close_screenshot(window, cx);
        let encoded = cx.background_spawn(async move { pixels.encode_png() });
        cx.spawn_in(window, async move |this, cx| {
            let result = encoded.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(png) => {
                    cx.write_clipboard(
                        ClipboardKind::Standard,
                        ClipboardItem::new_image(&Image::from_bytes(ImageFormat::PNG, png)),
                    );
                    this.show_notice("Copied the screenshot", None, window, cx);
                }
                Err(error) => {
                    log::error!("Unable to copy a screenshot: {error:#}");
                    this.show_notice("Unable to copy the screenshot", None, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn download_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pixels) = self.screenshot_pixels() else {
            return;
        };
        let title = self
            .screenshot
            .as_ref()
            .and_then(|screenshot| self.tabs.iter().find(|tab| tab.id == screenshot.tab))
            .map(|tab| tab.title.to_string())
            .unwrap_or_default();
        self.close_screenshot(window, cx);
        let Some(directory) = Hub::global(cx).screenshots_directory() else {
            self.show_notice(
                "There is no downloads folder to save the screenshot in",
                None,
                window,
                cx,
            );
            return;
        };
        let name = file_name(&title, &jiff::ZonedDateTime::now());
        let saved = cx.background_spawn(async move { save(&pixels, &directory, &name) });
        cx.spawn_in(window, async move |this, cx| {
            let result = saved.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(path) => {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    this.show_notice(format!("Saved {name}"), Some(path), window, cx);
                }
                Err(error) => {
                    log::error!("Unable to save a screenshot: {error:#}");
                    this.show_notice("Unable to save the screenshot", None, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn automation_screenshot_action(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match action {
            "start" if self.screenshot.is_none() => self.toggle_screenshot(window, cx),
            "visible" => self.save_visible_screenshot(cx),
            "full_page" => self.save_full_page_screenshot(cx),
            "copy" => self.copy_screenshot(window, cx),
            "download" => self.download_screenshot(window, cx),
            "cancel" => self.close_screenshot(window, cx),
            "start" => return Err("a screenshot is being taken already".into()),
            other => return Err(format!("{other:?} isn't something a screenshot does")),
        }
        Ok(())
    }

    pub(super) fn automation_screenshot(&self) -> serde_json::Value {
        let Some(screenshot) = &self.screenshot else {
            return serde_json::Value::Null;
        };
        let element = match &screenshot.stage {
            Stage::Selecting { hover, .. } => hover.element,
            _ => None,
        };
        let rect = |bounds: Bounds<Pixels>| {
            [
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            ]
        };
        let (stage, picture, selection) = match &screenshot.stage {
            Stage::Capturing => ("capturing", None, None),
            Stage::Selecting {
                still, selection, ..
            } => ("selecting", Some(still), *selection),
            Stage::CapturingFullPage { still } => ("capturing_full_page", Some(still), None),
            Stage::Preview {
                picture,
                full_page: false,
            } => ("preview", Some(picture), None),
            Stage::Preview {
                picture,
                full_page: true,
            } => ("full_page_preview", Some(picture), None),
        };
        serde_json::json!({
            "tab": screenshot.tab,
            "stage": stage,
            "size": picture.map(|picture| [picture.pixels.width, picture.pixels.height]),
            "selection": selection.map(rect),
            "element": element.map(rect),
        })
    }
}
