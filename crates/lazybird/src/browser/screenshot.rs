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
    AnyElement, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, FocusHandle, Hsla,
    Image, ImageFormat, ImageFrame, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, RenderImage, Window, canvas, div, hsla, img, point, prelude::*,
    px, size,
};
use gpui_component::{
    Icon,
    button::{Button, ButtonVariants as _},
};
use gpui_kit_assets::IconName;
use serde::Deserialize;

use super::{Browser, EngineState, new_tab_page};
use crate::{
    engine::{Frame, TabId},
    hub::Hub,
    theme::Theme,
};

const ELEMENT_SCRIPT: &str = include_str!("element_at_point.js");

const HANDLE_SIZE: f32 = 12.;
/// A press this far from an edge of the selection still takes hold of the edge.
const EDGE_REACH: f32 = 6.;
/// A smaller selection goes when the drag ends. A press that moves less than this in both directions is a click.
const MIN_SELECTION: f32 = 4.;
const ACTIONS_GAP: f32 = 8.;
const ACTIONS_HEIGHT: f32 = 40.;
/// The code assumes this width for the row of buttons, to keep the row inside the page.
const ACTIONS_WIDTH: f32 = 240.;
const PREVIEW_MARGIN: f32 = 24.;
const MAX_FULL_PAGE_PREVIEW_WIDTH: f32 = 960.;
/// GPUI textures are no larger than this. So a longer screenshot of the whole page shows shrunk. The copy and the saved
/// file keep the full size.
const MAX_SHOWN_SIDE: u32 = 8192;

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

#[derive(Clone, Copy, Debug)]
enum Drag {
    Select {
        anchor: Point<Pixels>,
    },
    /// `grab` is the position of the press, relative to the origin of the selection.
    Move {
        grab: Point<Pixels>,
    },
    Resize {
        original: Bounds<Pixels>,
        edges: Edges,
    },
}

impl Drag {
    fn cursor(self) -> CursorStyle {
        match self {
            Self::Select { .. } => CursorStyle::Crosshair,
            Self::Move { .. } => CursorStyle::ClosedHand,
            Self::Resize { edges, .. } => edges.cursor(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Edges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

impl Edges {
    fn cursor(self) -> CursorStyle {
        let horizontal = self.left || self.right;
        let vertical = self.top || self.bottom;
        match (horizontal, vertical) {
            (true, true) if self.left == self.top => CursorStyle::ResizeUpLeftDownRight,
            (true, true) => CursorStyle::ResizeUpRightDownLeft,
            (true, false) => CursorStyle::ResizeLeftRight,
            (false, true) => CursorStyle::ResizeUpDown,
            (false, false) => CursorStyle::Crosshair,
        }
    }
}

/// `pixels` is the screenshot in device pixels. `image` is what shows, and it can be smaller.
struct Picture {
    pixels: Bitmap,
    image: Arc<RenderImage>,
}

/// BGRA pixels, row by row.
#[derive(Clone)]
struct Bitmap {
    width: u32,
    height: u32,
    bgra: Arc<Vec<u8>>,
}

impl Picture {
    fn new(frame: Frame) -> Option<Self> {
        let Frame {
            width,
            height,
            device_pixel_ratio: _,
            bgra,
        } = frame;
        let factor = width.max(height).div_ceil(MAX_SHOWN_SIDE).max(1);
        let pixels = Bitmap {
            width,
            height,
            bgra: Arc::new(bgra),
        };
        let shown = pixels.shrink(factor)?;
        let image = match ImageFrame::from_bgra(
            shown.width,
            shown.height,
            Arc::unwrap_or_clone(shown.bgra),
            Duration::ZERO,
        ) {
            Ok(image) => image,
            Err(error) => {
                log::error!("Unable to show a screenshot: {error:#}");
                return None;
            }
        };
        Some(Self {
            pixels,
            image: Arc::new(RenderImage::from_frames([image])),
        })
    }
}

impl Bitmap {
    /// Returns `None` when the shrunk picture has no pixels.
    fn shrink(&self, factor: u32) -> Option<Self> {
        if factor <= 1 {
            return Some(self.clone());
        }
        let width = self.width / factor;
        let height = self.height / factor;
        if width == 0 || height == 0 {
            return None;
        }
        let area = factor * factor;
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            for x in 0..width {
                let mut sums = [0u32; 4];
                for dy in 0..factor {
                    let row = ((y * factor + dy) * self.width + x * factor) as usize * 4;
                    for pixel in self.bgra[row..row + factor as usize * 4].as_chunks::<4>().0 {
                        for (sum, channel) in sums.iter_mut().zip(pixel) {
                            *sum += u32::from(*channel);
                        }
                    }
                }
                bgra.extend(sums.map(|sum| (sum / area) as u8));
            }
        }
        Some(Self {
            width,
            height,
            bgra: Arc::new(bgra),
        })
    }

    /// The rectangle must be inside the picture.
    fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Self {
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for row in y..y + height {
            let start = (row * self.width + x) as usize * 4;
            bgra.extend_from_slice(&self.bgra[start..start + width as usize * 4]);
        }
        Self {
            width,
            height,
            bgra: Arc::new(bgra),
        }
    }

    fn encode_png(&self) -> Result<Vec<u8>> {
        let mut rgb = Vec::with_capacity(self.width as usize * self.height as usize * 3);
        for [blue, green, red, _] in self.bgra.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[*red, *green, *blue]);
        }
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgb)?;
        writer.finish()?;
        Ok(png)
    }
}

fn bounds_between(a: Point<Pixels>, b: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::from_corners(
        point(a.x.min(b.x), a.y.min(b.y)),
        point(a.x.max(b.x), a.y.max(b.y)),
    )
}

fn grab(selection: Bounds<Pixels>, at: Point<Pixels>) -> Option<Drag> {
    let reach = px(EDGE_REACH);
    let within_x = at.x >= selection.left() - reach && at.x <= selection.right() + reach;
    let within_y = at.y >= selection.top() - reach && at.y <= selection.bottom() + reach;
    let near = |edge: Pixels, position: Pixels| (position - edge).abs() <= reach;
    let edges = Edges {
        left: within_y && near(selection.left(), at.x),
        right: within_y && near(selection.right(), at.x),
        top: within_x && near(selection.top(), at.y),
        bottom: within_x && near(selection.bottom(), at.y),
    };
    if edges != Edges::default() {
        return Some(Drag::Resize {
            original: selection,
            edges,
        });
    }
    selection.contains(&at).then(|| Drag::Move {
        grab: at - selection.origin,
    })
}

/// The regions must match what [`grab`] takes hold of.
fn cursor_regions(selection: Bounds<Pixels>) -> Vec<(Bounds<Pixels>, CursorStyle)> {
    let reach = px(EDGE_REACH);
    let (left, top, right, bottom) = (
        selection.left(),
        selection.top(),
        selection.right(),
        selection.bottom(),
    );
    let inner_width = (selection.size.width - reach * 2.).max(px(0.));
    let inner_height = (selection.size.height - reach * 2.).max(px(0.));
    let corner = |x: Pixels, y: Pixels| {
        Bounds::new(point(x - reach, y - reach), size(reach * 2., reach * 2.))
    };
    let edges = |left: bool, right: bool, top: bool, bottom: bool| {
        Edges {
            left,
            right,
            top,
            bottom,
        }
        .cursor()
    };
    vec![
        (
            Bounds::new(
                point(left + reach, top + reach),
                size(inner_width, inner_height),
            ),
            CursorStyle::OpenHand,
        ),
        (
            Bounds::new(
                point(left + reach, top - reach),
                size(inner_width, reach * 2.),
            ),
            edges(false, false, true, false),
        ),
        (
            Bounds::new(
                point(left + reach, bottom - reach),
                size(inner_width, reach * 2.),
            ),
            edges(false, false, false, true),
        ),
        (
            Bounds::new(
                point(left - reach, top + reach),
                size(reach * 2., inner_height),
            ),
            edges(true, false, false, false),
        ),
        (
            Bounds::new(
                point(right - reach, top + reach),
                size(reach * 2., inner_height),
            ),
            edges(false, true, false, false),
        ),
        (corner(left, top), edges(true, false, true, false)),
        (corner(right, top), edges(false, true, true, false)),
        (corner(left, bottom), edges(true, false, false, true)),
        (corner(right, bottom), edges(false, true, false, true)),
    ]
}

/// Firefox uses the same name.
fn file_name(title: &str, now: &jiff::ZonedDateTime) -> String {
    let title = title
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let title: String = title.chars().take(80).collect();
    let stamp = now.strftime("%Y-%m-%d at %H-%M-%S");
    if title.is_empty() {
        format!("Screenshot {stamp}")
    } else {
        format!("Screenshot {stamp} {}", title.trim_end())
    }
}

fn free_path(directory: &Path, name: &str) -> PathBuf {
    let mut path = directory.join(format!("{name}.png"));
    let mut number = 2;
    while path.exists() {
        path = directory.join(format!("{name} ({number}).png"));
        number += 1;
    }
    path
}

fn save(pixels: &Bitmap, directory: &Path, name: &str) -> Result<PathBuf> {
    let png = pixels.encode_png()?;
    std::fs::create_dir_all(directory)
        .with_context(|| format!("Unable to make the folder {}", directory.display()))?;
    let path = free_path(directory, name);
    std::fs::write(&path, png).with_context(|| format!("Unable to write {}", path.display()))?;
    Ok(path)
}

fn shade() -> Hsla {
    hsla(0., 0., 0., 0.45)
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
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                        ImageFormat::PNG,
                        png,
                    )));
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

    pub(super) fn render_screenshot_button(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        super::toolbar_button(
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

    pub(super) fn render_screenshot(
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
                .cursor_pointer()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_screenshots_after_the_time_and_the_title() {
        let now: jiff::ZonedDateTime = "2026-12-17T09:05:03[UTC]".parse().unwrap();
        assert_eq!(
            file_name("  Reddit: the front page / of\tthe internet ", &now),
            "Screenshot 2026-12-17 at 09-05-03 Reddit the front page of the internet"
        );
        assert_eq!(file_name("", &now), "Screenshot 2026-12-17 at 09-05-03");
    }

    #[test]
    fn the_cursor_says_what_a_press_takes_hold_of() {
        let selection = Bounds::new(point(px(100.), px(100.)), size(px(200.), px(100.)));
        let mut checked = 0;
        for x in (80..=320).step_by(3) {
            for y in (80..=220).step_by(3) {
                // Test between whole points. At a whole point, two parts meet, and either answer is correct.
                let at = point(px(x as f32 + 0.5), px(y as f32 + 0.5));
                let expected = match grab(selection, at) {
                    Some(drag @ Drag::Resize { .. }) => Some(drag.cursor()),
                    Some(Drag::Move { .. }) => Some(CursorStyle::OpenHand),
                    Some(Drag::Select { .. }) | None => None,
                };
                let regions: Vec<CursorStyle> = cursor_regions(selection)
                    .into_iter()
                    .filter(|(region, _)| region.contains(&at))
                    .map(|(_, cursor)| cursor)
                    .collect();
                match expected {
                    Some(cursor) if !regions.is_empty() => {
                        assert!(
                            regions.contains(&cursor),
                            "at {at:?}: {regions:?}, not {cursor:?}"
                        );
                        checked += 1;
                    }
                    Some(cursor) => panic!("nothing shows {cursor:?} at {at:?}"),
                    None => assert!(
                        regions.is_empty(),
                        "at {at:?}, outside the selection: {regions:?}"
                    ),
                }
            }
        }
        assert!(checked > 100);
        let corner = |x: f32, y: f32| grab(selection, point(px(x), px(y))).map(Drag::cursor);
        assert_eq!(corner(100., 100.), Some(CursorStyle::ResizeUpLeftDownRight));
        assert_eq!(corner(300., 200.), Some(CursorStyle::ResizeUpLeftDownRight));
        assert_eq!(corner(300., 100.), Some(CursorStyle::ResizeUpRightDownLeft));
        assert_eq!(corner(100., 200.), Some(CursorStyle::ResizeUpRightDownLeft));
        assert_eq!(corner(200., 100.), Some(CursorStyle::ResizeUpDown));
        assert_eq!(corner(100., 150.), Some(CursorStyle::ResizeLeftRight));
        assert_eq!(
            Drag::Move {
                grab: point(px(0.), px(0.))
            }
            .cursor(),
            CursorStyle::ClosedHand
        );
    }

    #[test]
    fn shrinks_a_picture_to_the_mean_of_its_pixels() {
        let pixels = Bitmap {
            width: 2,
            height: 2,
            bgra: Arc::new(vec![
                0, 0, 0, 255, 100, 0, 0, 255, 0, 200, 0, 255, 0, 0, 40, 255,
            ]),
        };
        let shrunk = pixels.shrink(2).unwrap();
        assert_eq!((shrunk.width, shrunk.height), (1, 1));
        assert_eq!(*shrunk.bgra, vec![25, 50, 10, 255]);
    }
}
