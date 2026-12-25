use super::*;

pub(super) const HANDLE_SIZE: f32 = 12.;

/// A press this far from an edge of the selection still takes hold of the edge.
pub(super) const EDGE_REACH: f32 = 6.;

/// A smaller selection goes when the drag ends. A press that moves less than this in both directions is a click.
pub(super) const MIN_SELECTION: f32 = 4.;

#[derive(Clone, Copy, Debug)]
pub(super) enum Drag {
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
    pub(super) fn cursor(self) -> CursorStyle {
        match self {
            Self::Select { .. } => CursorStyle::Crosshair,
            Self::Move { .. } => CursorStyle::ClosedHand,
            Self::Resize { edges, .. } => edges.cursor(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Edges {
    pub(super) left: bool,
    pub(super) right: bool,
    pub(super) top: bool,
    pub(super) bottom: bool,
}

impl Edges {
    pub(super) fn cursor(self) -> CursorStyle {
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

pub(super) fn bounds_between(a: Point<Pixels>, b: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::from_corners(
        point(a.x.min(b.x), a.y.min(b.y)),
        point(a.x.max(b.x), a.y.max(b.y)),
    )
}

pub(super) fn grab(selection: Bounds<Pixels>, at: Point<Pixels>) -> Option<Drag> {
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
pub(super) fn cursor_regions(selection: Bounds<Pixels>) -> Vec<(Bounds<Pixels>, CursorStyle)> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
