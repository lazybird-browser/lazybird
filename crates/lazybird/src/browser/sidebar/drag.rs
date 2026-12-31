use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::browser) enum DropPlace {
    Before,
    /// The dropped tab and the target tab go into one group.
    Into,
    After,
}

pub struct DraggedSidebarEdge;

impl Render for DraggedSidebarEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Clone)]
pub struct DraggedTab {
    pub(in crate::browser) tab: TabId,
    pub(in crate::browser) title: SharedString,
    pub(in crate::browser) favicon: Option<Arc<RenderImage>>,
    pub(in crate::browser) theme: Theme,
    pub(in crate::browser) width: f32,
    /// Where the pointer took the tab, from the tab's top left.
    pub(in crate::browser) grab: Rc<Cell<Point<Pixels>>>,
}

impl DraggedTab {
    pub(in crate::browser) fn new(
        tab: TabId,
        title: SharedString,
        favicon: Option<Arc<RenderImage>>,
        theme: Theme,
        width: f32,
    ) -> Self {
        Self {
            tab,
            title,
            favicon,
            theme,
            width,
            grab: Rc::default(),
        }
    }

    /// The view that follows the pointer in the window. It draws nothing where the tab's ghost follows the pointer
    /// instead, since the window would cut it off at its edges.
    pub(in crate::browser) fn start(
        &self,
        grab: Point<Pixels>,
        cx: &mut App,
    ) -> Entity<DragPreview> {
        self.grab.set(grab);
        let shows = !crate::browser::tabs::drag::has_ghosts(cx);
        let dragged = self.clone();
        cx.new(|_| DragPreview { dragged, shows })
    }

    pub(in crate::browser) fn size(&self) -> Size<Pixels> {
        size(px(self.width - 24.), px(TAB_HEIGHT))
    }

    pub(in crate::browser) fn look(&self, opacity: f32) -> Div {
        let theme = self.theme.on_selected();
        div()
            .w(self.size().width)
            .h(self.size().height)
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .bg(theme.selected)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .opacity(opacity)
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .child(tab_icon(self.favicon.clone(), TabIconLook::Loaded, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(self.title.clone()),
            )
    }
}

pub struct DragPreview {
    dragged: DraggedTab,
    shows: bool,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().when(self.shows, |this| this.child(self.dragged.look(0.9)))
    }
}

impl Browser {
    /// `index` gets the list without the moved tab, and returns a position in that list.
    pub(in crate::browser) fn move_tab(&mut self, tab: TabId, index: impl FnOnce(&[Tab]) -> usize) {
        let Some(from) = self.tab_index(tab) else {
            return;
        };
        let moved = self.tabs.remove(from);
        let to = index(&self.tabs).min(self.tabs.len());
        self.tabs.insert(to, moved);
        if to != from {
            self.moved_tab = Some(tab);
        }
    }

    pub(in crate::browser) fn unpin_dragged_tab(&mut self, dragged: TabId, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(dragged)
            && std::mem::take(&mut tab.pinned)
        {
            cx.notify();
        }
    }

    pub(in crate::browser) fn drop_tab_on_pinned_tab(
        &mut self,
        dragged: TabId,
        target: TabId,
        cx: &mut Context<Self>,
    ) {
        if dragged == target {
            return;
        }
        if let Some(tab) = self.tab_mut(dragged) {
            tab.pinned = true;
            tab.group = None;
        }
        self.move_tab(dragged, |tabs| {
            tabs.iter()
                .position(|tab| tab.id == target)
                .map_or(0, |index| index + 1)
        });
        self.prune_groups();
        cx.notify();
    }

    pub(super) fn drop_tab_on_tab(
        &mut self,
        dragged: TabId,
        target: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dragged == target {
            return;
        }
        self.unpin_dragged_tab(dragged, cx);
        let Some(target_group) = self
            .tabs
            .iter()
            .find(|tab| tab.id == target)
            .map(|tab| tab.group)
        else {
            return;
        };
        let (group, created) = match target_group {
            Some(group) => (group, false),
            None => {
                let group = self.create_group();
                if let Some(tab) = self.tab_mut(target) {
                    tab.group = Some(group);
                }
                (group, true)
            }
        };
        if let Some(tab) = self.tab_mut(dragged) {
            tab.group = Some(group);
        }
        self.move_tab(dragged, |tabs| {
            tabs.iter()
                .position(|tab| tab.id == target)
                .map_or(tabs.len(), |index| index + 1)
        });
        self.prune_groups();
        if created {
            self.edit_group(group, window, cx);
        }
        cx.notify();
    }

    pub(in crate::browser) fn drop_tab_on_group(
        &mut self,
        dragged: TabId,
        group: GroupId,
        cx: &mut Context<Self>,
    ) {
        self.unpin_dragged_tab(dragged, cx);
        if let Some(tab) = self.tab_mut(dragged) {
            tab.group = Some(group);
        }
        self.move_tab(dragged, |tabs| {
            tabs.iter()
                .rposition(|tab| tab.group == Some(group))
                .map_or(tabs.len(), |index| index + 1)
        });
        self.prune_groups();
        cx.notify();
    }

    pub(in crate::browser) fn drop_tab_at_end(&mut self, dragged: TabId, cx: &mut Context<Self>) {
        self.unpin_dragged_tab(dragged, cx);
        if let Some(tab) = self.tab_mut(dragged) {
            tab.group = None;
        }
        self.move_tab(dragged, |tabs| tabs.len());
        self.prune_groups();
        cx.notify();
    }
}
