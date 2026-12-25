use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::browser) enum TabIconLook {
    Loaded,
    Loading,
    /// The engine has no page for the tab, as Ladybird shows it: a faded icon in a dashed ring.
    Unloaded,
}

impl TabIconLook {
    pub(in crate::browser) fn of(tab: &Tab) -> Self {
        if tab.unloaded {
            Self::Unloaded
        } else if tab.is_loading {
            Self::Loading
        } else {
            Self::Loaded
        }
    }
}

pub(in crate::browser) fn tab_icon(
    favicon: Option<Arc<RenderImage>>,
    look: TabIconLook,
    theme: Theme,
) -> AnyElement {
    let icon: AnyElement = match favicon {
        Some(favicon) => img(favicon).size(px(16.)).into_any_element(),
        None => div()
            .size(px(8.))
            .rounded_full()
            .bg(if look == TabIconLook::Loading {
                theme.accent
            } else {
                theme.muted_text
            })
            .into_any_element(),
    };
    let unloaded = look == TabIconLook::Unloaded;
    div()
        .relative()
        .w(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .when(unloaded, |this| this.opacity(0.5))
                .child(icon),
        )
        .when(unloaded, |this| {
            this.child(
                div()
                    .debug_selector(|| "unloaded-ring".into())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(unloaded_ring(theme).size_full()),
            )
        })
        .into_any_element()
}

/// Ladybird's sizes for the ring.
pub(super) fn unloaded_ring(theme: Theme) -> gpui::Canvas<()> {
    pub(super) const RADIUS: f32 = 9.25;
    pub(super) const LINE_WIDTH: f32 = 1.5;
    pub(super) const DASHES: f32 = 10.;
    pub(super) const DASH_FRACTION: f32 = 0.65;
    let color = theme.muted_text;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let period = std::f32::consts::TAU * RADIUS / DASHES;
            let mut path = PathBuilder::stroke(px(LINE_WIDTH)).dash_array(&[
                px(period * DASH_FRACTION),
                px(period * (1. - DASH_FRACTION)),
            ]);
            let center = bounds.center();
            let radii = point(px(RADIUS), px(RADIUS));
            let top = point(center.x, center.y - px(RADIUS));
            let bottom = point(center.x, center.y + px(RADIUS));
            path.move_to(top);
            path.arc_to(radii, px(0.), false, true, bottom);
            path.arc_to(radii, px(0.), false, true, top);
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
}
