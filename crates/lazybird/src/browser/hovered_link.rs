use gpui::{
    AnyElement, AvailableSpace, Bounds, DispatchPhase, MouseMoveEvent, Pixels, Point, SharedString,
    canvas, div, point, prelude::*, px, size,
};

use crate::theme::Theme;

/// A link is taller than the point that the pointer is at. So the address also moves away from a pointer this close to
/// it.
const POINTER_CLEARANCE: f32 = 12.;

const MAX_WIDTH: f32 = 600.;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
}

/// The address of the link under the pointer, in the bottom left corner of the page area. It shows in the bottom right
/// corner while the pointer is where it would cover the link.
pub(super) fn hovered_link_address(address: SharedString, theme: Theme) -> impl IntoElement {
    canvas(
        move |area, window, cx| {
            let max_width = px(MAX_WIDTH).min(area.size.width);
            let available_space = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let mut label = address_label(address.clone(), Side::Left, max_width, theme);
            let label_size = label.layout_as_root(available_space, window, cx);
            let left = Bounds::new(
                point(area.left(), area.bottom() - label_size.height),
                label_size,
            );
            let side = side_clear_of(window.mouse_position(), left);
            let origin = match side {
                Side::Left => left.origin,
                Side::Right => {
                    label = address_label(address, side, max_width, theme);
                    label.layout_as_root(available_space, window, cx);
                    point(area.right() - label_size.width, left.top())
                }
            };
            label.prepaint_at(origin, window, cx);
            (label, left, side)
        },
        |_, (mut label, left, side), window, cx| {
            label.paint(window, cx);
            // The engine reports only a change of the link, not the moves within it.
            let view = window.current_view();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && side_clear_of(event.position, left) != side {
                    cx.notify(view);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn side_clear_of(pointer: Point<Pixels>, left: Bounds<Pixels>) -> Side {
    if left.dilate(px(POINTER_CLEARANCE)).contains(&pointer) {
        Side::Right
    } else {
        Side::Left
    }
}

fn address_label(address: SharedString, side: Side, max_width: Pixels, theme: Theme) -> AnyElement {
    div()
        .debug_selector(|| "hovered-link".into())
        .max_w(max_width)
        .px_2()
        .py_1()
        .map(|this| match side {
            Side::Left => this.rounded_tr_md().border_r_1(),
            Side::Right => this.rounded_tl_md().border_l_1(),
        })
        .bg(theme.status)
        .border_t_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .text_color(theme.muted_text)
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(address)
        .into_any_element()
}
