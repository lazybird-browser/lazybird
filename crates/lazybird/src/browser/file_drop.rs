//! Files dragged from outside the browser go to the page under the pointer, which reads them when they enter it. GPUI
//! turns the system's drag into moves and a release of the primary button, which reach GPUI's elements also over the
//! page's native view. The new tab page isn't a page of the engine's, so it opens the files dropped on it. The tab bar opens
//! them in new tabs.

use gpui::{
    Bounds, DispatchPhase, Div, DragMoveEvent, ExternalPaths, FileDropEvent, MouseUpEvent, Pixels,
    Point, Window, canvas, div, prelude::*,
};

use super::{Browser, OpenTab, TabPlacement};
use crate::{
    engine::{FileDragStep, TabId},
    page::modifier_bits,
};

impl Browser {
    /// Holds the page of `tab` and passes it the files dragged over it.
    pub(super) fn file_drop_target(&self, tab: TabId, cx: &mut Context<Self>) -> Div {
        let browser = cx.entity().downgrade();
        div()
            .size_full()
            .relative()
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<ExternalPaths>, window, cx| {
                    this.drag_files_over_page(tab, event, window, cx)
                },
            ))
            // The drop doesn't wait for the pointer to be over this element: what GPUI draws over the page while
            // something is dragged, such as the zone that opens a split, takes the pointer.
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        window.on_mouse_event({
                            let browser = browser.clone();
                            move |event: &MouseUpEvent, phase, window, cx| {
                                if phase != DispatchPhase::Capture {
                                    return;
                                }
                                let position = device_position(bounds, event.position, window);
                                let modifiers = modifier_bits(&window.modifiers());
                                browser
                                    .update(cx, |this, _| {
                                        this.drop_files_on_page(tab, position, modifiers)
                                    })
                                    .ok();
                            }
                        });
                        window.on_mouse_event({
                            let browser = browser.clone();
                            move |event: &FileDropEvent, _, _, cx| {
                                if matches!(event, FileDropEvent::Exited | FileDropEvent::Ended) {
                                    browser.update(cx, |this, _| this.end_file_drag()).ok();
                                }
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
    }

    /// Holds the new tab page of `tab`, which opens the files dropped on it: the first in `tab`, and the others in new
    /// tabs after it, as Ladybird's Qt UI does.
    pub(super) fn new_tab_page_drop_target(&self, tab: TabId, cx: &mut Context<Self>) -> Div {
        div().size_full().relative().on_drop(cx.listener(
            move |this, files: &ExternalPaths, window, cx| {
                this.open_dropped_files(tab, files, window, cx)
            },
        ))
    }

    fn open_dropped_files(
        &mut self,
        tab: TabId,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(engine), Some((first, others))) = (&self.engine, files.paths().split_first())
        else {
            return;
        };
        engine.load(tab, &first.to_string_lossy());
        if self.active_tab == Some(tab) {
            window.focus(&self.active_pane_focus(), cx);
        }
        let mut after = tab;
        for path in others {
            let options = OpenTab {
                placement: TabPlacement::After(after),
                background: true,
                ..OpenTab::default()
            };
            if let Some(opened) = self.open_tab_with(&path.to_string_lossy(), options, window, cx) {
                after = opened;
            }
        }
    }

    /// The first file shows, as when another application opens the files. No tab loses its page to a file.
    pub(super) fn open_files_dropped_on_tab_bar(
        &mut self,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files: Vec<String> = files
            .paths()
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        self.open_urls(&files, window, cx);
    }

    /// Every page in the window hears each move, also when the pointer is over another page.
    fn drag_files_over_page(
        &mut self,
        tab: TabId,
        event: &DragMoveEvent<ExternalPaths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = &self.engine else {
            return;
        };
        let over_page = event.bounds.contains(&event.event.position);
        let position = device_position(event.bounds, event.event.position, window);
        let modifiers = modifier_bits(&window.modifiers());
        match self.file_drag_tab {
            Some(dragged_over) if dragged_over == tab => {
                if over_page {
                    engine.file_drag(tab, FileDragStep::Move, position, modifiers);
                } else {
                    engine.file_drag(tab, FileDragStep::Leave, position, modifiers);
                    self.file_drag_tab = None;
                }
            }
            dragged_over if over_page => {
                if let Some(left) = dragged_over {
                    engine.file_drag(left, FileDragStep::Leave, position, modifiers);
                }
                let paths = event.drag(cx).paths().to_vec();
                engine.file_drag(tab, FileDragStep::Enter(paths), position, modifiers);
                self.file_drag_tab = Some(tab);
            }
            _ => {}
        }
    }

    fn drop_files_on_page(&mut self, tab: TabId, position: (f32, f32), modifiers: u32) {
        if self.file_drag_tab != Some(tab) {
            return;
        }
        self.file_drag_tab = None;
        if let Some(engine) = &self.engine {
            engine.file_drag(tab, FileDragStep::Drop, position, modifiers);
        }
    }

    fn end_file_drag(&mut self) {
        if let (Some(tab), Some(engine)) = (self.file_drag_tab.take(), &self.engine) {
            engine.file_drag(tab, FileDragStep::Leave, (0., 0.), 0);
        }
    }
}

fn device_position(bounds: Bounds<Pixels>, position: Point<Pixels>, window: &Window) -> (f32, f32) {
    let offset = position - bounds.origin;
    let scale_factor = window.scale_factor();
    (
        offset.x.as_f32() * scale_factor,
        offset.y.as_f32() * scale_factor,
    )
}
