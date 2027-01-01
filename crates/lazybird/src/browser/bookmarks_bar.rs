use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Context, DragMoveEvent, Entity,
    FocusHandle, Focusable as _, KeyDownEvent, MouseButton, MouseMoveEvent, Pixels, Point,
    SharedString, Stateful, Subscription, Task, WeakEntity, Window, div, ease_out_quint, img,
    point, prelude::*, px,
};
use gpui_component::{
    Icon,
    button::{Button, ButtonVariants as _},
    input::{self, Input, InputEvent, InputState},
    menu::PopupMenu,
};
use gpui_kit_assets::IconName;

use super::{
    Browser, ShowBookmarks, ToggleBookmark, ToggleBookmarksBar,
    dialog_focus::move_focus_on_tab,
    new_tab_page::encode_favicon,
    page_popups::{Entry, MenuContents, RenderRow},
    tabs::on_browser,
};
use crate::{
    bookmarks::{BookmarkId, BookmarkNode, Bookmarks},
    engine::{ExtensionMenuOwner, HistoryPage, ShowBookmarksBar},
    theme::Theme,
    ui_state::EditedTopSite,
};

pub const BOOKMARKS_BAR_HEIGHT: f32 = 30.;
const BOOKMARK_ICON_SIZE: Pixels = px(14.);
/// The measures of a row of gpui-component's menu, at the default size of a rem.
const MENU_ROW_HEIGHT: Pixels = px(26.);
const MENU_ROW_PADDING: Pixels = px(8.);
const MENU_ROW_MAX_WIDTH: Pixels = px(492.);
const MENU_ICON_WIDTH: Pixels = px(12.);
const MENU_ICON_GAP: Pixels = px(4.);
/// Centers a bookmark's icon on the narrower place that a menu has for an icon, so that all labels line up.
const MENU_ICON_MARGIN: Pixels = px(-1.);
const BAR_SLIDE: Duration = Duration::from_millis(180);

#[derive(Clone, Copy)]
pub(super) struct BarSlide {
    id: usize,
    shows: bool,
}

#[derive(Clone)]
pub(super) enum EditorKind {
    Edit(BookmarkId),
    NewBookmark {
        folder: Option<BookmarkId>,
    },
    NewFolder {
        parent: Option<BookmarkId>,
    },
    /// A site of the new tab page, as it is before the edit.
    TopSite(EditedTopSite),
}

pub(super) struct BookmarkEditor {
    kind: EditorKind,
    /// Contains the fields and the buttons.
    focus: FocusHandle,
    name: Entity<InputState>,
    /// `None` for a folder.
    url: Option<Entity<InputState>>,
    error: Option<SharedString>,
    /// The new address of a site of the new tab page, while the engine reads it as a URL.
    checked_address: Option<String>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone)]
pub struct DraggedBookmark {
    id: BookmarkId,
    title: SharedString,
    theme: Theme,
}

fn folder_icon(theme: Theme) -> Icon {
    Icon::new(IconName::Folder)
        .size(BOOKMARK_ICON_SIZE)
        .text_color(theme.muted_text)
}

/// The icon of the page or the folder. A page whose icon the engine didn't send shows the first letter of its title.
fn bookmark_icon(
    node: &BookmarkNode,
    bookmarks: &Bookmarks,
    image_selector: String,
    theme: Theme,
) -> AnyElement {
    let icon_hash = match node {
        BookmarkNode::Folder { .. } => {
            return folder_icon(theme).into_any_element();
        }
        BookmarkNode::Bookmark { icon_hash, .. } => icon_hash,
    };
    if let Some(icon) = icon_hash.as_ref().and_then(|hash| bookmarks.icon(hash)) {
        return img(icon)
            .debug_selector(move || image_selector)
            .size(BOOKMARK_ICON_SIZE)
            .flex_none()
            .into_any_element();
    }
    let initial: SharedString = node
        .label()
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "\u{2022}".into())
        .into();
    div()
        .size(BOOKMARK_ICON_SIZE)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .bg(theme.hover)
        .text_color(theme.muted_text)
        .text_size(px(9.))
        .child(initial)
        .into_any_element()
}

/// The page of the active tab, dragged by the button at the start of its address.
#[derive(Clone)]
pub struct DraggedPage {
    pub address: SharedString,
    pub theme: Theme,
}

impl Render for DraggedPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        render_dragged(self.address.clone(), self.theme)
    }
}

impl Render for DraggedBookmark {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        render_dragged(self.title.clone(), self.theme)
    }
}

fn render_dragged(label: SharedString, theme: Theme) -> impl IntoElement {
    div()
        .max_w(px(240.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .px_2()
        .h(px(24.))
        .flex()
        .items_center()
        .rounded_md()
        .bg(theme.selected)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .opacity(0.9)
        .text_color(theme.text)
        .font_family(".SystemUIFont")
        .text_size(px(12.))
        .child(label)
}

#[derive(Clone, Copy, PartialEq)]
enum DragSource {
    Bar,
    /// The way from a folder's menu to the bar goes over the page.
    Menu,
    Address,
}

/// Where a dragged item goes when it is dropped.
#[derive(Clone, Debug, PartialEq)]
enum BookmarkDrop {
    /// Before the item that has this index in the folder now, or in the bar for `None`. The number of items is the end.
    At {
        folder: Option<BookmarkId>,
        index: usize,
    },
    IntoFolder(BookmarkId),
}

#[derive(Clone, Debug, PartialEq)]
enum DropArea {
    Bar,
    /// The row of this item in a folder's menu.
    Row(BookmarkId),
}

#[derive(Clone, Debug, PartialEq)]
struct DropHint {
    /// The place under the pointer. Every place hears of each move, and only this one takes the hint away.
    area: DropArea,
    drop: BookmarkDrop,
}

/// An item's place in a folder's menu.
#[derive(Clone)]
struct MenuRow {
    item: DraggedBookmark,
    folder: Option<BookmarkId>,
    index: usize,
    is_last: bool,
}

type Submenus = Rc<RefCell<HashMap<BookmarkId, WeakEntity<PopupMenu>>>>;

/// The bookmarks that an open menu shows, to find what a change of the bookmarks changes in it.
pub(super) struct FolderMenu {
    /// `None` for all bookmarks.
    folder: Option<BookmarkId>,
    shown: Vec<BookmarkNode>,
    submenus: Submenus,
}

#[derive(Default)]
pub(super) struct BookmarksBar {
    /// The pointer is over the toolbar or the bookmarks bar. With the on-hover setting, this shows the bookmarks bar.
    pub(super) hovered: bool,
    /// The bar slides in or out. A bar that slides out still shows until the slide ends.
    slide: Option<BarSlide>,
    slides: usize,
    _slide_end: Option<Task<()>>,
    /// The bounds of the last paint, in window coordinates. The menus of the bar's folders open below these bounds.
    pub(super) bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The bounds of the items in the last paint, in the order of the bar.
    item_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// Where the item that is dragged over the bar would go.
    drop_hint: Option<DropHint>,
    /// Where the bookmark that is being dragged comes from. `None` once the mouse button is up.
    drag_source: Option<DragSource>,
    editor: Option<BookmarkEditor>,
}

impl Browser {
    pub(super) fn toggle_bookmark(
        &mut self,
        _: &ToggleBookmark,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let Some(engine) = &self.engine else {
            return;
        };
        if !super::can_bookmark(&tab.url) {
            return;
        }
        let existing = self.bookmarks.borrow().ids_for_url(&tab.url);
        if existing.is_empty() {
            engine.add_bookmark(Some(tab.id), None, &tab.url, &tab.title, usize::MAX);
        }
        for id in existing {
            engine.remove_bookmark(id);
        }
    }

    /// The bookmarks that every window shares changed.
    pub fn bookmarks_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_location_bar(cx);
        self.update_folder_menu(window, cx);
        cx.notify();
    }

    /// Shows the bookmarks as they are now in the open menu of a folder. Only the menus of changed folders are built
    /// again, so that the other submenus stay open.
    fn update_folder_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(FolderMenu {
            folder,
            shown,
            submenus,
        }) = self
            .page_popup
            .as_mut()
            .and_then(|popup| popup.folder_menu.take())
        else {
            return;
        };
        let children = self
            .bookmarks
            .borrow()
            .children(folder.as_ref())
            .map(<[_]>::to_vec);
        let (Some(children), Some(menu)) = (children, self.open_page_popup_menu().cloned()) else {
            self.close_page_popup(cx);
            window.focus(&self.page_focus, cx);
            return;
        };
        let entries = self.folder_menu_entries(folder.as_ref(), &children, &submenus, cx);
        self.update_changed_menus(&menu, &entries, &shown, &children, &submenus, window, cx);
        if let Some(popup) = &mut self.page_popup {
            popup.set_entries(entries);
            popup.folder_menu = Some(FolderMenu {
                folder,
                shown: children,
                submenus,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_changed_menus(
        &self,
        menu: &Entity<PopupMenu>,
        entries: &[Entry],
        shown: &[BookmarkNode],
        children: &[BookmarkNode],
        submenus: &Submenus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_same_item = |(old, new): (&BookmarkNode, &BookmarkNode)| match (old, new) {
            (BookmarkNode::Folder { .. }, BookmarkNode::Folder { .. }) => {
                old.id() == new.id() && old.label() == new.label()
            }
            _ => old == new,
        };
        if shown.len() != children.len() || !shown.iter().zip(children).all(is_same_item) {
            Self::rebuild_menu(menu, entries.to_vec(), window, cx);
            return;
        }
        // The entries of a folder's menu start with its items.
        for ((old, new), entry) in shown.iter().zip(children).zip(entries) {
            let (
                BookmarkNode::Folder { children: old, .. },
                BookmarkNode::Folder {
                    id, children: new, ..
                },
                Entry::Submenu { entries, .. },
            ) = (old, new, entry)
            else {
                continue;
            };
            let submenu = submenus.borrow().get(id).and_then(WeakEntity::upgrade);
            if let Some(submenu) = submenu {
                self.update_changed_menus(&submenu, entries, old, new, submenus, window, cx);
            }
        }
    }

    /// `None` when the drop would leave the dragged item where it is, or put a folder into itself. `fraction` is how far
    /// the pointer is along the item `index` of the folder.
    fn drop_beside_or_into(
        &self,
        folder: Option<&BookmarkId>,
        index: usize,
        fraction: f32,
        dragged: Option<&BookmarkId>,
    ) -> Option<BookmarkDrop> {
        let bookmarks = self.bookmarks.borrow();
        let goes_into_itself = |folder: &BookmarkId| {
            dragged.is_some_and(|dragged| bookmarks.is_within(folder, dragged))
        };
        if folder.is_some_and(goes_into_itself) {
            return None;
        }
        let items = bookmarks.children(folder)?;
        let mut index = index;
        if let Some(item) = items.get(index) {
            if let BookmarkNode::Folder { id, children, .. } = item
                && (0.3..=0.7).contains(&fraction)
            {
                let is_in_folder = children.iter().any(|child| Some(child.id()) == dragged);
                return (!is_in_folder && !goes_into_itself(id))
                    .then(|| BookmarkDrop::IntoFolder(id.clone()));
            }
            if fraction >= 0.5 {
                index += 1;
            }
        }
        let stays = items
            .iter()
            .position(|item| Some(item.id()) == dragged)
            .is_some_and(|current| index == current || index == current + 1);
        (!stays).then(|| BookmarkDrop::At {
            folder: folder.cloned(),
            index,
        })
    }

    /// `None` when a drop at the position would leave the dragged item where it is. `dragged` is `None` for a page that
    /// is no item yet.
    fn bookmark_drop_at(
        &self,
        position: Point<Pixels>,
        dragged: Option<&BookmarkId>,
    ) -> Option<BookmarkDrop> {
        if !self.bookmarks_bar.bounds.get().contains(&position) {
            return None;
        }
        let item_count = self.bookmarks.borrow().items().len();
        let item_bounds = self.bookmarks_bar.item_bounds.borrow();
        let (index, fraction) = item_bounds
            .iter()
            .take(item_count)
            .enumerate()
            .find(|(_, bounds)| position.x < bounds.right())
            .map_or((item_count, 0.), |(index, bounds)| {
                (index, (position.x - bounds.left()) / bounds.size.width)
            });
        self.drop_beside_or_into(None, index, fraction, dragged)
    }

    /// Returns whether a bookmark was being dragged. The caller ends GPUI's drag.
    pub(super) fn forget_bookmark_drag(&mut self) -> bool {
        self.bookmarks_bar.drop_hint = None;
        self.bookmarks_bar.drag_source.take().is_some()
    }

    pub(super) fn bookmark_drag_ended(&mut self) {
        self.bookmarks_bar.drag_source = None;
    }

    fn bookmark_dragged(
        &mut self,
        event: &DragMoveEvent<DraggedBookmark>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = event.event.position;
        // In a low window, a long menu moves up over the bar, and would take the drops there. The pointer left the menu, so
        // the bookmark goes elsewhere.
        if self.page_popup_bounds().is_some_and(|menu| {
            menu.intersects(&self.bookmarks_bar.bounds.get()) && !menu.contains(&position)
        }) {
            self.close_page_popup(cx);
            window.focus(&self.page_focus, cx);
        }
        let drop = self.bookmark_drop_at(position, Some(&event.drag(cx).id));
        self.show_drop_hint(DropArea::Bar, drop, cx);
    }

    fn bookmark_dragged_over_menu(
        &mut self,
        row: &MenuRow,
        event: &DragMoveEvent<DraggedBookmark>,
        cx: &mut Context<Self>,
    ) {
        let position = event.event.position;
        let drop = event.bounds.contains(&position).then(|| {
            let fraction = (position.y - event.bounds.top()) / event.bounds.size.height;
            let dragged = &event.drag(cx).id;
            self.drop_beside_or_into(row.folder.as_ref(), row.index, fraction, Some(dragged))
        });
        self.show_drop_hint(DropArea::Row(row.item.id.clone()), drop.flatten(), cx);
    }

    /// The menu stays open, and shows the new order once the engine sends it.
    fn drop_bookmark_on_menu(
        &mut self,
        row: &MenuRow,
        dragged: &BookmarkId,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let Some(hint) = self.bookmarks_bar.drop_hint.take() else {
            return;
        };
        if hint.area == DropArea::Row(row.item.id.clone()) {
            self.move_dragged_bookmark(dragged, hint.drop);
        }
    }

    fn move_dragged_bookmark(&self, id: &BookmarkId, drop: BookmarkDrop) {
        match drop {
            BookmarkDrop::At { folder, index } => {
                if let Some(engine) = &self.engine {
                    engine.move_bookmark(id.clone(), folder, index);
                }
            }
            BookmarkDrop::IntoFolder(folder) => self.move_bookmark_into(id, Some(&folder)),
        }
    }

    fn page_dragged(&mut self, event: &DragMoveEvent<DraggedPage>, cx: &mut Context<Self>) {
        let drop = self.bookmark_drop_at(event.event.position, None);
        self.show_drop_hint(DropArea::Bar, drop, cx);
    }

    fn drops(&self, drop: &BookmarkDrop) -> bool {
        self.bookmarks_bar
            .drop_hint
            .as_ref()
            .is_some_and(|hint| hint.drop == *drop)
    }

    /// `drop` is `None` when the pointer is not over the area, or when a drop there would change nothing.
    fn show_drop_hint(
        &mut self,
        area: DropArea,
        drop: Option<BookmarkDrop>,
        cx: &mut Context<Self>,
    ) {
        let shown = self.bookmarks_bar.drop_hint.as_ref();
        if drop.is_none() && shown.is_some_and(|hint| hint.area != area) {
            return;
        }
        let hint = drop.map(|drop| DropHint { area, drop });
        if self.bookmarks_bar.drop_hint != hint {
            self.bookmarks_bar.drop_hint = hint;
            cx.notify();
        }
    }

    fn drop_bookmark(
        &mut self,
        id: &BookmarkId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bookmarks_bar.drop_hint = None;
        cx.notify();
        let Some(drop) = self.bookmark_drop_at(position, Some(id)) else {
            return;
        };
        self.move_dragged_bookmark(id, drop);
        if self.page_popup_is_open() {
            self.close_page_popup(cx);
            window.focus(&self.page_focus, cx);
        }
    }

    /// The page of the active tab, which the user dragged here by its address, becomes a bookmark.
    fn drop_page(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.bookmarks_bar.drop_hint = None;
        cx.notify();
        let (folder, index) = match self.bookmark_drop_at(position, None) {
            Some(BookmarkDrop::At { folder, index }) => (folder, index),
            Some(BookmarkDrop::IntoFolder(folder)) => (Some(folder), usize::MAX),
            None => return,
        };
        if let (Some(engine), Some(tab)) = (&self.engine, self.active_tab())
            && super::can_bookmark(&tab.url)
        {
            engine.add_bookmark(Some(tab.id), folder, &tab.url, &tab.title, index);
        }
    }

    pub(super) fn page_drag_started(&mut self) {
        self.bookmarks_bar.drag_source = Some(DragSource::Address);
    }

    /// The line in the gap before the item `index`, where the dragged item would go.
    fn render_bookmark_drop_line(&self, index: usize, theme: Theme) -> Option<AnyElement> {
        let folder = None;
        self.drops(&BookmarkDrop::At { folder, index }).then(|| {
            div()
                .debug_selector(move || format!("bookmark-drop-line-{index}"))
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-3.))
                .w(px(2.))
                .rounded_full()
                .bg(theme.accent)
                .into_any_element()
        })
    }

    fn move_bookmark_into(&self, id: &BookmarkId, folder: Option<&BookmarkId>) {
        if let Some(engine) = &self.engine {
            engine.move_bookmark_to_end(id.clone(), folder.cloned());
        }
    }

    pub(super) fn active_tab_is_bookmarked(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| !tab.url.is_empty() && self.bookmarks.borrow().contains(&tab.url))
    }

    fn open_bookmark(
        &mut self,
        url: &str,
        in_new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (&self.engine, self.active_tab) {
            (Some(engine), Some(tab)) if !in_new_tab => {
                engine.load(tab, url);
                window.focus(&self.page_focus, cx);
            }
            _ => self.open_tab(url, window, cx),
        }
    }

    fn open_all_in_tabs(
        &mut self,
        folder: &BookmarkId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let urls = self
            .bookmarks
            .borrow()
            .get(folder)
            .map(BookmarkNode::urls)
            .unwrap_or_default();
        for url in urls {
            self.open_tab(&url, window, cx);
        }
    }

    /// Every menu of the bar ends with these entries. `show_bookmarks_menu` drops the entries from the "Show Bookmarks
    /// Bar" submenu on. So that submenu must stay after the other entries.
    fn bar_menu_entries(&self, folder: Option<BookmarkId>, cx: &mut Context<Self>) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let parent = folder.clone();
        let can_add = self
            .active_tab()
            .is_some_and(|tab| super::can_bookmark(&tab.url));
        let shown = self.appearance_settings.show_bookmarks_bar;
        let show = |label: &'static str, value: ShowBookmarksBar| {
            Entry::item(
                label,
                on_browser(&browser, move |this, _, _| {
                    this.set_show_bookmarks_bar(value)
                }),
            )
            .checked(shown == value)
        };
        vec![
            Entry::Separator,
            Entry::item(
                "Add Bookmark\u{2026}",
                on_browser(&browser, move |this, window, cx| {
                    let folder = folder.clone();
                    this.open_bookmark_editor(EditorKind::NewBookmark { folder }, window, cx)
                }),
            )
            .enabled(can_add),
            Entry::item(
                "New Folder\u{2026}",
                on_browser(&browser, move |this, window, cx| {
                    let parent = parent.clone();
                    this.open_bookmark_editor(EditorKind::NewFolder { parent }, window, cx)
                }),
            ),
            Entry::Separator,
            Entry::submenu(
                "Show Bookmarks Bar",
                vec![
                    show("Always", ShowBookmarksBar::Always),
                    show("Never", ShowBookmarksBar::Never).shortcut(ToggleBookmarksBar),
                    show(
                        "Only When Hovering the Navigation Toolbar",
                        ShowBookmarksBar::OnHover,
                    ),
                    show("Only on the New Tab Page", ShowBookmarksBar::OnNewTabPage),
                ],
            ),
        ]
    }

    fn move_to_entries(&self, id: &BookmarkId, cx: &mut Context<Self>) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let move_into = |folder: Option<BookmarkId>| {
            let id = id.clone();
            on_browser(&browser, move |this, _, _| {
                this.move_bookmark_into(&id, folder.as_ref())
            })
        };
        let mut entries = vec![Entry::item("Bookmarks Bar", move_into(None))];
        let folders = self.bookmarks.borrow().folders();
        if !folders.is_empty() {
            entries.push(Entry::Separator);
        }
        let mut inside_moved: Option<usize> = None;
        for folder in folders {
            // A folder cannot move into itself or into a folder inside it. This check needs the depth-first order of
            // `folders`.
            if inside_moved.is_some_and(|depth| folder.depth > depth) {
                continue;
            }
            inside_moved = None;
            if folder.id == *id {
                inside_moved = Some(folder.depth);
                continue;
            }
            let label = format!("{}{}", "    ".repeat(folder.depth), folder.label);
            entries.push(Entry::item(label, move_into(Some(folder.id))));
        }
        entries
    }

    fn show_bookmark_menu(&mut self, id: &BookmarkId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(contents) = self.bookmark_menu(id, cx) {
            self.show_chrome_menu(contents, window, cx);
        }
    }

    /// `None` when the bookmark is gone.
    fn bookmark_menu(&self, id: &BookmarkId, cx: &mut Context<Self>) -> Option<MenuContents> {
        let mut entries = self.bookmark_entries(id, cx)?;
        let folder = self.bookmarks.borrow().folder_for_new_items(id);
        entries.extend(self.bar_menu_entries(folder, cx));
        let owner = ExtensionMenuOwner::Bookmark(id.clone());
        Some(self.with_extension_items(entries, self.active_tab, owner))
    }

    /// The folder's menu, which has the row, stays open under the bookmark's menu.
    fn show_bookmark_menu_from_row(
        &mut self,
        id: &BookmarkId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(contents) = self.bookmark_menu(id, cx) {
            self.show_chrome_menu_over_open_menu(contents, window, cx);
        }
    }

    /// `None` when the bookmark is gone.
    pub(super) fn bookmark_entries(
        &self,
        id: &BookmarkId,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Entry>> {
        let node = self.bookmarks.borrow().get(id).cloned()?;
        let browser = cx.entity().downgrade();
        let edit = |label: &'static str| {
            let id = id.clone();
            Entry::item(
                label,
                on_browser(&browser, move |this, window, cx| {
                    this.open_bookmark_editor(EditorKind::Edit(id.clone()), window, cx)
                }),
            )
        };
        let mut entries = match &node {
            BookmarkNode::Bookmark { url, .. } => {
                let url = url.to_string();
                vec![
                    Entry::item(
                        "Open",
                        on_browser(&browser, {
                            let url = url.clone();
                            move |this, window, cx| this.open_bookmark(&url, false, window, cx)
                        }),
                    ),
                    Entry::item(
                        "Open in New Tab",
                        on_browser(&browser, {
                            let url = url.clone();
                            move |this, window, cx| this.open_bookmark(&url, true, window, cx)
                        }),
                    ),
                    Entry::item("Open in New Window", {
                        let url = url.clone();
                        Rc::new(move |_, cx| {
                            crate::hub::Hub::open_window(
                                super::WindowContents::Urls(vec![url.clone()]),
                                cx,
                            )
                        })
                    }),
                    Entry::Separator,
                    Entry::item(
                        "Copy Link",
                        on_browser(&browser, move |_, _, cx| {
                            cx.write_clipboard(
                                gpui::ClipboardKind::Standard,
                                gpui::ClipboardItem::new_string(url.clone()),
                            )
                        }),
                    ),
                    edit("Edit\u{2026}"),
                ]
            }
            BookmarkNode::Folder { children, .. } => vec![
                Entry::item(
                    format!("Open All in Tabs ({})", node.urls().len()),
                    on_browser(&browser, {
                        let id = id.clone();
                        move |this, window, cx| this.open_all_in_tabs(&id, window, cx)
                    }),
                )
                .enabled(!children.is_empty()),
                Entry::item("Open All in New Window", {
                    let urls: Vec<String> = node.urls().iter().map(ToString::to_string).collect();
                    Rc::new(move |_, cx| {
                        crate::hub::Hub::open_window(super::WindowContents::Urls(urls.clone()), cx)
                    })
                })
                .enabled(!children.is_empty()),
                Entry::Separator,
                edit("Rename\u{2026}"),
            ],
        };
        entries.push(Entry::submenu("Move To", self.move_to_entries(id, cx)));
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            "Delete",
            on_browser(&browser, {
                let id = id.clone();
                move |this, _, _| {
                    if let Some(engine) = &this.engine {
                        engine.remove_bookmark(id.clone());
                    }
                }
            }),
        ));
        Some(entries)
    }

    /// For the sidebar's footer, where there is no bar.
    pub(super) fn show_bookmarks_menu(
        &mut self,
        position: Point<Pixels>,
        anchor: gpui::Anchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.bookmarks.borrow().items().to_vec();
        let submenus = Submenus::default();
        let entries = self.folder_menu_entries(None, &shown, &submenus, cx);
        self.show_chrome_menu_anchored(entries, position, anchor, px(220.), window, cx);
        self.set_folder_menu(None, shown, submenus);
    }

    fn set_folder_menu(
        &mut self,
        folder: Option<BookmarkId>,
        shown: Vec<BookmarkNode>,
        submenus: Submenus,
    ) {
        if let Some(popup) = &mut self.page_popup {
            popup.folder_menu = Some(FolderMenu {
                folder,
                shown,
                submenus,
            });
        }
    }

    /// The menu of a folder, or of all bookmarks for `None`.
    fn folder_menu_entries(
        &self,
        folder: Option<&BookmarkId>,
        children: &[BookmarkNode],
        submenus: &Submenus,
        cx: &mut Context<Self>,
    ) -> Vec<Entry> {
        if folder.is_some() {
            return self.folder_entries(folder, children, submenus, cx);
        }
        let mut entries = if children.is_empty() {
            vec![Entry::Label("No Bookmarks".into())]
        } else {
            self.folder_entries(None, children, submenus, cx)
        };
        // Leave out the "Show Bookmarks Bar" submenu, because there is no bar here.
        let commands = self
            .bar_menu_entries(None, cx)
            .into_iter()
            .take_while(|entry| !matches!(entry, Entry::Submenu { .. }))
            .chain([self.all_bookmarks_entry(cx)]);
        entries.extend(commands);
        entries
    }

    fn show_bookmarks_bar_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut entries = self.bar_menu_entries(None, cx);
        entries.push(Entry::Separator);
        entries.push(self.all_bookmarks_entry(cx));
        self.show_chrome_menu(entries, window, cx);
    }

    fn all_bookmarks_entry(&self, cx: &mut Context<Self>) -> Entry {
        Entry::item(
            "Manage Bookmarks",
            on_browser(&cx.entity().downgrade(), |this, window, cx| {
                this.show_bookmarks(&ShowBookmarks, window, cx)
            }),
        )
    }

    /// Lies over the row of an item in a folder's menu, and takes the items that are dropped there.
    fn render_row_drop_area(
        row: &MenuRow,
        browser: &WeakEntity<Self>,
        cx: &mut App,
    ) -> Stateful<gpui::Div> {
        let theme = row.item.theme;
        let drops = |drop: BookmarkDrop| {
            browser
                .read_with(cx, |this, _| this.drops(&drop))
                .unwrap_or(false)
        };
        let drops_at = |index| {
            drops(BookmarkDrop::At {
                folder: row.folder.clone(),
                index,
            })
        };
        let line = |index: usize| {
            div()
                .debug_selector(move || format!("bookmark-row-drop-line-{index}"))
                .absolute()
                .left_0()
                .right_0()
                .h(px(2.))
                .rounded_full()
                .bg(theme.accent)
        };
        let line_above = drops_at(row.index).then(|| line(row.index).top_0());
        let line_below =
            (row.is_last && drops_at(row.index + 1)).then(|| line(row.index + 1).bottom_0());
        let takes_drop = drops(BookmarkDrop::IntoFolder(row.item.id.clone()));
        div()
            .id("bookmark-drop-area")
            .absolute()
            .left_0()
            .right_0()
            // The rows are 2 apart. A drop between two rows must not miss both.
            .top(px(-1.))
            .bottom(px(-1.))
            .when(takes_drop, |this| {
                this.rounded_md().bg(theme.accent.opacity(0.25))
            })
            .on_drag_move({
                let (row, browser) = (row.clone(), browser.clone());
                move |event: &DragMoveEvent<DraggedBookmark>, _, cx| {
                    browser
                        .update(cx, |this, cx| {
                            this.bookmark_dragged_over_menu(&row, event, cx)
                        })
                        .ok();
                }
            })
            .on_drop({
                let (row, browser) = (row.clone(), browser.clone());
                move |dragged: &DraggedBookmark, _, cx| {
                    browser
                        .update(cx, |this, cx| {
                            this.drop_bookmark_on_menu(&row, &dragged.id, cx)
                        })
                        .ok();
                }
            })
            .children(line_above)
            .children(line_below)
    }

    fn start_menu_drag(
        browser: &WeakEntity<Self>,
        dragged: &DraggedBookmark,
        cx: &mut App,
    ) -> Entity<DraggedBookmark> {
        browser
            .update(cx, |this, _| {
                this.bookmarks_bar.drag_source = Some(DragSource::Menu)
            })
            .ok();
        cx.new(|_| dragged.clone())
    }

    /// Lies over the row of a folder in a folder's menu. The menu draws the row itself.
    fn folder_row_overlay(&self, row: MenuRow, cx: &mut Context<Self>) -> RenderRow {
        let browser = cx.entity().downgrade();
        let show_menu = on_browser(&browser, {
            let id = row.item.id.clone();
            move |this, window, cx| this.show_bookmark_menu_from_row(&id, window, cx)
        });
        Rc::new(move |_, cx| {
            let id = row.item.id.clone();
            let show_menu = show_menu.clone();
            let browser = browser.clone();
            Self::render_row_drop_area(&row, &browser, cx)
                .debug_selector(move || format!("bookmark-row-{}", id.0))
                .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                    cx.stop_propagation();
                    show_menu(window, cx)
                })
                .on_drag(row.item.clone(), move |dragged, _, _, cx| {
                    Self::start_menu_drag(&browser, dragged, cx)
                })
                .into_any_element()
        })
    }

    /// The row of a bookmark in a folder's menu, which has a menu of its own and can be dragged.
    fn bookmark_row(&self, node: &BookmarkNode, row: MenuRow, cx: &mut Context<Self>) -> RenderRow {
        let browser = cx.entity().downgrade();
        let dragged = row.item.clone();
        let bookmarks = self.bookmarks.clone();
        let node = node.clone();
        let open_in_new_tab = {
            let id = node.id().clone();
            on_browser(&browser, move |this, window, cx| {
                this.close_page_popup(cx);
                this.open_all_in_tabs(&id, window, cx)
            })
        };
        Rc::new(move |_, cx| {
            let drop_area = Self::render_row_drop_area(&row, &browser, cx);
            let open_in_new_tab = open_in_new_tab.clone();
            let browser = browser.clone();
            let id = dragged.id.clone();
            let icon = bookmark_icon(
                &node,
                &bookmarks.borrow(),
                format!("bookmark-row-icon-{}", id.0),
                dragged.theme,
            );
            div()
                .id("bookmark")
                .debug_selector(move || format!("bookmark-row-{}", id.0))
                .relative()
                // The drag must start anywhere in the row. So this covers the row's padding and its place for an icon.
                .ml(-(MENU_ROW_PADDING + MENU_ICON_WIDTH + MENU_ICON_GAP))
                .mr(-MENU_ROW_PADDING)
                .px(MENU_ROW_PADDING)
                .h(MENU_ROW_HEIGHT)
                // The menu does not shrink an item's own element, so a long title would run out of the menu.
                .max_w(MENU_ROW_MAX_WIDTH)
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(MENU_ICON_GAP)
                .child(
                    div()
                        .w(MENU_ICON_WIDTH)
                        .flex_none()
                        .child(div().mx(MENU_ICON_MARGIN).child(icon)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(dragged.title.clone()),
                )
                .child(drop_area)
                .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                    cx.stop_propagation();
                    open_in_new_tab(window, cx)
                })
                .on_mouse_down(MouseButton::Right, {
                    let id = dragged.id.clone();
                    let show_menu = on_browser(&browser, move |this, window, cx| {
                        this.show_bookmark_menu_from_row(&id, window, cx)
                    });
                    move |_, window, cx| {
                        cx.stop_propagation();
                        show_menu(window, cx)
                    }
                })
                .on_drag(dragged.clone(), move |dragged, _, _, cx| {
                    Self::start_menu_drag(&browser, dragged, cx)
                })
                .into_any_element()
        })
    }

    /// The entries start with one for each item of the folder.
    fn folder_entries(
        &self,
        folder: Option<&BookmarkId>,
        children: &[BookmarkNode],
        submenus: &Submenus,
        cx: &mut Context<Self>,
    ) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let row = |index: usize, child: &BookmarkNode| MenuRow {
            item: DraggedBookmark {
                id: child.id().clone(),
                title: child.label(),
                theme: self.theme,
            },
            folder: folder.cloned(),
            index,
            is_last: index + 1 == children.len(),
        };
        let mut entries: Vec<Entry> = children
            .iter()
            .enumerate()
            .map(|(index, child)| match child {
                BookmarkNode::Bookmark { url, .. } => {
                    let url = url.to_string();
                    Entry::item(
                        child.label(),
                        on_browser(&browser, move |this, window, cx| {
                            let in_new_tab = window.modifiers().secondary(cx);
                            this.open_bookmark(&url, in_new_tab, window, cx)
                        }),
                    )
                    .row(self.bookmark_row(child, row(index, child), cx))
                }
                BookmarkNode::Folder { id, children, .. } => {
                    let entries = self.folder_entries(Some(id), children, submenus, cx);
                    Entry::submenu(child.label(), entries)
                        .icon(folder_icon(self.theme).mx(MENU_ICON_MARGIN))
                        .overlay(self.folder_row_overlay(row(index, child), cx))
                        .on_build({
                            let (id, submenus) = (id.clone(), submenus.clone());
                            Rc::new(move |menu| {
                                submenus.borrow_mut().insert(id.clone(), menu.downgrade());
                            })
                        })
                }
            })
            .collect();
        if entries.is_empty() {
            entries.push(Entry::Label("Empty".into()));
        } else if children.iter().any(|child| !child.is_folder()) {
            let urls: Vec<String> = children
                .iter()
                .filter_map(|child| match child {
                    BookmarkNode::Bookmark { url, .. } => Some(url.to_string()),
                    BookmarkNode::Folder { .. } => None,
                })
                .collect();
            entries.push(Entry::Separator);
            entries.push(Entry::item(
                "Open All in Tabs",
                on_browser(&browser, move |this, window, cx| {
                    for url in &urls {
                        this.open_tab(url, window, cx);
                    }
                }),
            ));
        }
        entries
    }

    /// Opens the menu of the folder that is the item `index` of the bar.
    fn open_folder(
        &mut self,
        id: &BookmarkId,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.bookmarks_bar.item_bounds.borrow().get(index).copied() else {
            return;
        };
        let position = point(item.left(), self.bookmarks_bar.bounds.get().bottom());
        let Some(BookmarkNode::Folder { children, .. }) = self.bookmarks.borrow().get(id).cloned()
        else {
            return;
        };
        let submenus = Submenus::default();
        let entries = self.folder_menu_entries(Some(id), &children, &submenus, cx);
        self.show_chrome_menu_at(entries, position, window, cx);
        self.set_folder_menu(Some(id.clone()), children, submenus);
    }

    /// While the menu of one of the bar's folders is open, the pointer opens the other folders without a click.
    fn switch_open_folder(
        &mut self,
        id: &BookmarkId,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open_folder = self
            .page_popup
            .as_ref()
            .and_then(|popup| popup.folder_menu.as_ref())
            .and_then(|menu| menu.folder.as_ref());
        if open_folder.is_some_and(|open| open != id) {
            self.open_folder(id, index, window, cx);
        }
    }

    pub(super) fn open_bookmark_editor(
        &mut self,
        kind: EditorKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, url) = match &kind {
            EditorKind::Edit(id) => match self.bookmarks.borrow().get(id) {
                Some(BookmarkNode::Bookmark { url, title, .. }) => {
                    (title.to_string(), Some(url.to_string()))
                }
                Some(BookmarkNode::Folder { title, .. }) => (title.to_string(), None),
                None => return,
            },
            EditorKind::NewBookmark { .. } => {
                let Some(tab) = self.active_tab() else {
                    return;
                };
                (tab.title.to_string(), Some(tab.url.to_string()))
            }
            EditorKind::NewFolder { .. } => (String::new(), None),
            EditorKind::TopSite(site) => (site.title.clone(), Some(site.url.clone())),
        };
        let name = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("Name");
            field.set_value(title, window, cx);
            field
        });
        let url = url.map(|url| {
            cx.new(|cx| {
                let mut field = InputState::new(window, cx).placeholder("URL");
                field.set_value(url, window, cx);
                field
            })
        });
        let on_event = |this: &mut Self,
                        _: &Entity<InputState>,
                        event: &InputEvent,
                        window: &mut Window,
                        cx: &mut Context<Self>| {
            if let InputEvent::PressEnter { .. } = event {
                this.save_bookmark_edit(window, cx);
            }
        };
        let mut subscriptions = vec![cx.subscribe_in(&name, window, on_event)];
        if let Some(url) = &url {
            subscriptions.push(cx.subscribe_in(url, window, on_event));
        }
        window.focus(&name.focus_handle(cx), cx);
        name.update(cx, |field, cx| field.select_all(window, cx));
        self.bookmarks_bar.editor = Some(BookmarkEditor {
            kind,
            focus: cx.focus_handle(),
            name,
            url,
            error: None,
            checked_address: None,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    pub(super) fn edits_bookmark(&self) -> bool {
        self.bookmarks_bar.editor.is_some()
    }

    fn save_bookmark_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.bookmarks_bar.editor else {
            return;
        };
        let title = editor.name.read(cx).value().to_string();
        let url = editor
            .url
            .as_ref()
            .map(|url| url.read(cx).value().to_string());
        let title = title.trim();
        let error = match url.as_deref().map(str::trim) {
            Some("") if matches!(editor.kind, EditorKind::TopSite(_)) => {
                Some("A site needs a URL.")
            }
            Some("") => Some("A bookmark needs a URL."),
            None if title.is_empty() => Some("A folder needs a name."),
            _ => None,
        };
        if let Some(error) = error {
            editor.error = Some(error.into());
            cx.notify();
            return;
        }
        if let EditorKind::TopSite(site) = &editor.kind {
            let address = url.unwrap_or_default().trim().to_owned();
            if address != site.url {
                editor.error = None;
                editor.checked_address = Some(address.clone());
                if let Some(engine) = &self.engine {
                    engine.query_site_details(&address);
                }
                return;
            }
            let edited = EditedTopSite {
                title: title.to_owned(),
                ..site.clone()
            };
            if edited != *site {
                self.save_top_site(edited, cx);
            }
            self.close_bookmark_editor(window, cx);
            return;
        }
        if let Some(engine) = &self.engine {
            match (&editor.kind, url) {
                (EditorKind::TopSite(_), _) => {}
                (EditorKind::Edit(id), Some(url)) => engine.edit_bookmark(id.clone(), &url, title),
                (EditorKind::Edit(id), None) => engine.rename_bookmark_folder(id.clone(), title),
                (EditorKind::NewBookmark { folder }, url) => engine.add_bookmark(
                    self.active_tab,
                    folder.clone(),
                    &url.unwrap_or_default(),
                    title,
                    usize::MAX,
                ),
                (EditorKind::NewFolder { parent }, _) => {
                    engine.add_bookmark_folder(parent.clone(), title)
                }
            }
        }
        self.close_bookmark_editor(window, cx);
    }

    /// Saves the site of the new tab page whose new address the engine read, or shows that it is not a URL.
    pub(super) fn top_site_address_checked(
        &mut self,
        address: &str,
        page: Option<&HistoryPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.bookmarks_bar.editor else {
            return;
        };
        let EditorKind::TopSite(site) = &editor.kind else {
            return;
        };
        if editor.checked_address.as_deref() != Some(address) {
            return;
        }
        editor.checked_address = None;
        let Some(page) = page else {
            editor.error = Some("This is not a valid URL.".into());
            cx.notify();
            return;
        };
        let edited = EditedTopSite {
            position: site.position,
            replaced_site: site.replaced_site.clone(),
            url: page.url.clone(),
            site_key: page.site_key.clone(),
            title: editor.name.read(cx).value().trim().to_owned(),
            favicon_png: page.favicon_png.clone().map(encode_favicon),
        };
        self.save_top_site(edited, cx);
        self.close_bookmark_editor(window, cx);
    }

    /// The fields act on the keys that they know first. The buttons know neither Tab nor Escape.
    fn bookmark_editor_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &self.bookmarks_bar.editor else {
            return;
        };
        let fields: Vec<_> = [&editor.name]
            .into_iter()
            .chain(&editor.url)
            .cloned()
            .collect();
        if move_focus_on_tab(event, &editor.focus, &fields, window, cx) {
            return;
        }
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.close_bookmark_editor(window, cx);
        }
    }

    fn close_bookmark_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bookmarks_bar.editor.take().is_some() {
            window.focus(&self.page_focus, cx);
            cx.notify();
        }
    }

    /// As in Ladybird, the bar also shows when there are no bookmarks. Then it shows a hint about what it is for.
    pub(super) fn shows_bookmarks_bar(&self, cx: &App) -> bool {
        match self.appearance_settings.show_bookmarks_bar {
            ShowBookmarksBar::Always => true,
            ShowBookmarksBar::Never => false,
            ShowBookmarksBar::OnNewTabPage => {
                self.active_tab_is_new_tab_page() || self.active_tab_shows_custom_new_tab_page(cx)
            }
            ShowBookmarksBar::OnHover => self.bookmarks_bar.hovered,
        }
    }

    /// The engine saves the setting and sends the new settings back. The bar changes only then.
    pub(super) fn set_show_bookmarks_bar(&mut self, show: ShowBookmarksBar) {
        if let Some(engine) = &self.engine {
            engine.set_show_bookmarks_bar(show);
        }
    }

    /// The bar stays while a menu is open, because the menu can be a menu that opened from the bar.
    pub(super) fn end_bookmarks_bar_hover(&mut self, cx: &mut Context<Self>) {
        if !self.bookmarks_bar.hovered || self.page_popup_is_open() {
            return;
        }
        if self.bookmarks_bar.drag_source == Some(DragSource::Menu) && cx.has_active_drag() {
            return;
        }
        self.bookmarks_bar.hovered = false;
        self.slide_bookmarks_bar(true, cx);
        cx.notify();
    }

    /// Slides the bar in or out when it starts or stops showing. A tab switch does not call this, as the page changes
    /// at once with it.
    pub(super) fn slide_bookmarks_bar(&mut self, was_shown: bool, cx: &mut Context<Self>) {
        let shows = self.shows_bookmarks_bar(cx);
        if shows == was_shown {
            return;
        }
        self.bookmarks_bar.slides += 1;
        let id = self.bookmarks_bar.slides;
        self.bookmarks_bar.slide = Some(BarSlide { id, shows });
        self.bookmarks_bar._slide_end = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BAR_SLIDE).await;
            this.update(cx, |this, cx| {
                if this.bookmarks_bar.slide.is_some_and(|slide| slide.id == id) {
                    this.bookmarks_bar.slide = None;
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn bookmarks_bar_slides_out(&self) -> bool {
        self.bookmarks_bar.slide.is_some_and(|slide| !slide.shows)
    }

    /// The bar slides from under the toolbar, as its height grows from the top.
    pub(super) fn slide(&self, bar: AnyElement) -> AnyElement {
        let Some(BarSlide { id, shows }) = self.bookmarks_bar.slide else {
            return bar;
        };
        div()
            .debug_selector(|| "bookmarks-bar-slide".into())
            .flex_none()
            .flex()
            .flex_col()
            .justify_end()
            .overflow_hidden()
            .child(bar)
            .with_animation(
                ("bookmarks-bar-slide", id),
                Animation::new(BAR_SLIDE).with_easing(ease_out_quint()),
                move |this, delta| {
                    let shown = if shows { delta } else { 1. - delta };
                    this.h(px(BOOKMARKS_BAR_HEIGHT * shown))
                },
            )
            .into_any_element()
    }

    /// GPUI gets no mouse events over the native view of the page. So a scrim over the rest of the page finds when the
    /// pointer leaves the bar.
    pub(super) fn render_hovered_bookmarks_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.appearance_settings.show_bookmarks_bar != ShowBookmarksBar::OnHover {
            return Vec::new();
        }
        let Some(bar) = self.render_bookmarks_bar(theme, cx) else {
            return Vec::new();
        };
        let end_hover = cx.listener(|this: &mut Self, _: &MouseMoveEvent, _, cx| {
            this.end_bookmarks_bar_hover(cx)
        });
        let floating = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .shadow_md()
            .occlude()
            .child(self.slide(bar))
            .into_any_element();
        // A bar that slides out leaves the page to the pointer.
        if self.bookmarks_bar_slides_out() {
            return vec![floating];
        }
        vec![
            div()
                .id("bookmarks-bar-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_move(end_hover)
                .into_any_element(),
            floating,
        ]
    }

    fn render_bookmark_item(
        &self,
        node: &BookmarkNode,
        index: usize,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = node.id().clone();
        let title = node.label();
        let icon = bookmark_icon(
            node,
            &self.bookmarks.borrow(),
            format!("bookmark-icon-{index}"),
            theme,
        );
        let takes_drop = self.drops(&BookmarkDrop::IntoFolder(id.clone()));
        let url = match node {
            BookmarkNode::Bookmark { url, .. } => Some(url.to_string()),
            BookmarkNode::Folder { .. } => None,
        };
        let dragged = DraggedBookmark {
            id: id.clone(),
            title: title.clone(),
            theme,
        };

        div()
            .id(("bookmark", index))
            .debug_selector(move || format!("bookmark-{index}"))
            .relative()
            .flex_none()
            .max_w(px(180.))
            .h(px(24.))
            .px_1p5()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded_md()
            .text_color(theme.text)
            .hover(|this| this.bg(theme.hover))
            .when(takes_drop, |this| this.bg(theme.accent.opacity(0.25)))
            .children(self.render_bookmark_drop_line(index, theme))
            .child(icon)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(title),
            )
            .on_drag(dragged, {
                let browser = cx.entity().downgrade();
                move |dragged, _, _, cx| {
                    browser
                        .update(cx, |this, _| {
                            this.bookmarks_bar.drag_source = Some(DragSource::Bar)
                        })
                        .ok();
                    cx.new(|_| dragged.clone())
                }
            })
            .on_click(cx.listener({
                let (id, url) = (id.clone(), url.clone());
                move |this, event: &gpui::ClickEvent, window, cx| match &url {
                    Some(url) => {
                        this.open_bookmark(url, event.modifiers().secondary(cx), window, cx)
                    }
                    None => this.open_folder(&id, index, window, cx),
                }
            }))
            .when(node.is_folder(), |this| {
                let id = id.clone();
                this.on_mouse_move(
                    cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                        // A bookmark that is dragged out of the open menu goes into the folder, and its menu must stay.
                        if event.pressed_button.is_none() {
                            this.switch_open_folder(&id, index, window, cx)
                        }
                    }),
                )
            })
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| match &url {
                        Some(url) => this.open_bookmark(url, true, window, cx),
                        None => this.open_all_in_tabs(&id, window, cx),
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_bookmark_menu(&id, window, cx)
                }),
            )
            .into_any_element()
    }

    /// `None` while the bar is hidden.
    pub(super) fn render_bookmarks_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shows = self.shows_bookmarks_bar(cx);
        if !shows && !self.bookmarks_bar_slides_out() {
            return None;
        }
        let nodes = self.bookmarks.borrow().items().to_vec();
        let item_count = nodes.len();
        let items: Vec<AnyElement> = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| self.render_bookmark_item(node, index, theme, cx))
            .collect();
        let shows_hint = self.bookmarks.borrow().are_known_to_be_empty();
        let bar = div()
            // The items must stay the first children, as `item_bounds` pairs the children with them by index.
            .on_children_prepainted({
                let item_bounds = self.bookmarks_bar.item_bounds.clone();
                move |children, _, _| {
                    *item_bounds.borrow_mut() = children.into_iter().take(item_count).collect()
                }
            })
            .id("bookmarks-bar")
            .debug_selector(move || {
                if shows {
                    "bookmarks-bar".into()
                } else {
                    "bookmarks-bar-sliding-out".into()
                }
            })
            .relative()
            .h(px(BOOKMARKS_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .overflow_hidden()
            .bg(theme.chrome)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<DraggedBookmark>, window, cx| {
                    this.bookmark_dragged(event, window, cx)
                },
            ))
            .on_drop(cx.listener(|this, dragged: &DraggedBookmark, window, cx| {
                this.drop_bookmark(&dragged.id, window.mouse_position(), window, cx)
            }))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedPage>, _, cx| {
                    this.page_dragged(event, cx)
                }),
            )
            .on_drop(cx.listener(|this, _: &DraggedPage, window, cx| {
                this.drop_page(window.mouse_position(), cx)
            }))
            .children(items)
            .child(
                gpui::canvas(
                    {
                        let bounds = self.bookmarks_bar.bounds.clone();
                        move |area, _, _| bounds.set(area)
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .when(shows_hint, |this| {
                this.child(
                    div()
                        .debug_selector(|| "bookmarks-bar-hint".into())
                        .px_1()
                        .text_color(theme.muted_text)
                        .child("Bookmarks added with \u{2606} will show here"),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h(px(24.))
                    .children(self.render_bookmark_drop_line(item_count, theme)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.show_bookmarks_bar_menu(window, cx)),
            );
        Some(bar.into_any_element())
    }

    pub(super) fn render_bookmark_editor(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.bookmarks_bar.editor.as_ref()?;
        let label = |text: &'static str| {
            div()
                .text_size(px(12.))
                .text_color(theme.muted_text)
                .child(text)
        };
        let heading = match editor.kind {
            EditorKind::Edit(_) if editor.url.is_none() => "Rename Folder",
            EditorKind::Edit(_) => "Edit Bookmark",
            EditorKind::NewBookmark { .. } => "Add Bookmark",
            EditorKind::NewFolder { .. } => "New Folder",
            EditorKind::TopSite(_) => "Edit Site",
        };
        Some(
            gpui::deferred(
                div()
                    .id("bookmark-editor-scrim")
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(96.))
                    .bg(gpui::black().opacity(if theme.is_dark { 0.45 } else { 0.2 }))
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.close_bookmark_editor(window, cx)),
                    )
                    .child(
                        div()
                            .id("bookmark-editor")
                            .debug_selector(|| "bookmark-editor".into())
                            .w(px(420.))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .rounded_xl()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_2xl()
                            .text_color(theme.text)
                            .key_context("BookmarkEditor")
                            .track_focus(&editor.focus)
                            .on_key_down(cx.listener(Self::bookmark_editor_key_down))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                                this.close_bookmark_editor(window, cx)
                            }))
                            // The field already told of the key. If the key goes on, it types a new line over the
                            // selected text while the fields wait for the engine.
                            .on_action(|_: &input::Enter, _, _| {})
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(heading),
                            )
                            .child(label("Name"))
                            .child(
                                div()
                                    .debug_selector(|| "bookmark-name".into())
                                    .child(Input::new(&editor.name).h(px(30.))),
                            )
                            .when_some(editor.url.as_ref(), |this, url| {
                                this.child(label("URL")).child(
                                    div()
                                        .debug_selector(|| "bookmark-url".into())
                                        .child(Input::new(url).h(px(30.))),
                                )
                            })
                            .when_some(editor.error.clone(), |this, error| {
                                this.child(
                                    div()
                                        .debug_selector(|| "bookmark-error".into())
                                        .text_size(px(12.))
                                        .text_color(theme.warning)
                                        .child(error),
                                )
                            })
                            .child(
                                div()
                                    .pt_2()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("bookmark-cancel")
                                            .debug_selector(|| "bookmark-cancel".into())
                                            .label("Cancel")
                                            .ghost()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_bookmark_editor(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("bookmark-save")
                                            .debug_selector(|| "bookmark-save".into())
                                            .label("Save")
                                            .primary()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.save_bookmark_edit(window, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }
}
