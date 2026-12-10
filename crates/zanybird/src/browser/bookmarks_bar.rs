//! The bookmarks bar under the toolbar: its bookmarks and folders, their menus, and the dialog that adds or edits one.
//!
//! A folder on the bar opens as a menu, with its folders as submenus. Dragging a bookmark onto a folder puts it in the
//! folder, and onto another bookmark puts it before that one.

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Entity, Focusable as _, MouseButton, MouseMoveEvent, Pixels, Point,
    SharedString, Subscription, Window, div, img, point, prelude::*, px,
};
use gpui_component::{
    Icon,
    button::{Button, ButtonVariants as _},
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use super::{Browser, ToggleBookmark, ToggleBookmarksBar, page_popups::Entry, tabs::on_browser};
use crate::{
    bookmarks::{BookmarkId, BookmarkNode},
    engine::ShowBookmarksBar,
    theme::Theme,
};

pub const BOOKMARKS_BAR_HEIGHT: f32 = 30.;

/// What the bookmark dialog does once saved.
#[derive(Clone, Copy)]
enum EditorKind {
    Edit(BookmarkId),
    NewBookmark { folder: Option<BookmarkId> },
    NewFolder { parent: Option<BookmarkId> },
}

/// The dialog that adds a bookmark or a folder, or renames one and changes a bookmark's URL.
pub(super) struct BookmarkEditor {
    kind: EditorKind,
    name: Entity<InputState>,
    /// The URL field, which a folder has none of.
    url: Option<Entity<InputState>>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// A bookmark or folder being dragged along the bar.
pub struct DraggedBookmark {
    id: BookmarkId,
    title: SharedString,
    theme: Theme,
}

impl Render for DraggedBookmark {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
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
            .child(self.title.clone())
    }
}

impl Browser {
    /// Bookmarks the active tab's page, or removes its bookmark.
    pub(super) fn toggle_bookmark(
        &mut self,
        _: &ToggleBookmark,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let (url, title) = (tab.url.clone(), tab.title.clone());
        if !super::can_bookmark(&url) {
            return;
        }
        self.bookmarks.borrow_mut().toggle(&url, &title);
        cx.refresh_windows();
        self.sync_location_bar(cx);
        cx.notify();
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
        folder: BookmarkId,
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

    /// The end of every menu of the bar: adding to it, and when it shows.
    fn bar_menu_entries(&self, folder: Option<BookmarkId>, cx: &mut Context<Self>) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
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
                    this.open_bookmark_editor(EditorKind::NewBookmark { folder }, window, cx)
                }),
            )
            .enabled(can_add),
            Entry::item(
                "New Folder\u{2026}",
                on_browser(&browser, move |this, window, cx| {
                    this.open_bookmark_editor(EditorKind::NewFolder { parent: folder }, window, cx)
                }),
            ),
            Entry::Separator,
            Entry::Submenu(
                "Show Bookmarks Bar".into(),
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

    /// A menu that moves the item to the bar, or into one of the folders it is not itself.
    fn move_to_entries(&self, id: BookmarkId, cx: &mut Context<Self>) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let move_into = |folder: Option<BookmarkId>| {
            on_browser(&browser, move |this, _, cx| {
                this.bookmarks.borrow_mut().move_into(id, folder);
                cx.refresh_windows();
            })
        };
        let mut entries = vec![Entry::item("Bookmarks Bar", move_into(None))];
        let folders = self.bookmarks.borrow().folders();
        if !folders.is_empty() {
            entries.push(Entry::Separator);
        }
        let mut inside_moved: Option<usize> = None;
        for folder in folders {
            // A folder does not go into itself, nor into the folders in it.
            if inside_moved.is_some_and(|depth| folder.depth > depth) {
                continue;
            }
            inside_moved = None;
            if folder.id == id {
                inside_moved = Some(folder.depth);
                continue;
            }
            let label = format!("{}{}", "    ".repeat(folder.depth), folder.title);
            entries.push(Entry::item(label, move_into(Some(folder.id))));
        }
        entries
    }

    fn show_bookmark_menu(&mut self, id: BookmarkId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = self.bookmarks.borrow().get(id).cloned() else {
            return;
        };
        let browser = cx.entity().downgrade();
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
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()))
                        }),
                    ),
                    Entry::item(
                        "Edit\u{2026}",
                        on_browser(&browser, move |this, window, cx| {
                            this.open_bookmark_editor(EditorKind::Edit(id), window, cx)
                        }),
                    ),
                ]
            }
            BookmarkNode::Folder { children, .. } => vec![
                Entry::item(
                    format!("Open All in Tabs ({})", node.urls().len()),
                    on_browser(&browser, move |this, window, cx| {
                        this.open_all_in_tabs(id, window, cx)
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
                Entry::item(
                    "Rename\u{2026}",
                    on_browser(&browser, move |this, window, cx| {
                        this.open_bookmark_editor(EditorKind::Edit(id), window, cx)
                    }),
                ),
            ],
        };
        entries.push(Entry::Submenu(
            "Move To".into(),
            self.move_to_entries(id, cx),
        ));
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            "Delete",
            on_browser(&browser, move |this, _, cx| {
                this.bookmarks.borrow_mut().remove(id);
                this.sync_location_bar(cx);
                cx.refresh_windows();
            }),
        ));
        let folder = node.is_folder().then_some(id);
        entries.extend(self.bar_menu_entries(folder, cx));
        self.show_chrome_menu(entries, window, cx);
    }

    /// Every bookmark, in a menu with the folders as submenus, as for the sidebar's footer, where there is no bar.
    pub(super) fn show_bookmarks_menu(
        &mut self,
        position: Point<Pixels>,
        anchor: gpui::Anchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.bookmarks.borrow().items().to_vec();
        let mut entries = if items.is_empty() {
            vec![Entry::Label("No Bookmarks".into())]
        } else {
            self.folder_entries(&items, cx)
        };
        // The bar's own menu, without when the bar shows, which it does not here.
        entries.extend(
            self.bar_menu_entries(None, cx)
                .into_iter()
                .take_while(|entry| !matches!(entry, Entry::Submenu(..))),
        );
        self.show_chrome_menu_anchored(entries, position, anchor, px(220.), window, cx);
    }

    fn show_bookmarks_bar_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.bar_menu_entries(None, cx);
        self.show_chrome_menu(entries, window, cx);
    }

    /// The items of a folder, as the menu that opens from it on the bar lists them.
    fn folder_entries(&self, children: &[BookmarkNode], cx: &mut Context<Self>) -> Vec<Entry> {
        let browser = cx.entity().downgrade();
        let mut entries: Vec<Entry> = children
            .iter()
            .map(|child| match child {
                BookmarkNode::Bookmark { url, title, .. } => {
                    let label = if title.is_empty() {
                        url.clone()
                    } else {
                        title.clone()
                    };
                    let url = url.to_string();
                    Entry::item(
                        label,
                        on_browser(&browser, move |this, window, cx| {
                            this.open_bookmark(&url, false, window, cx)
                        }),
                    )
                }
                BookmarkNode::Folder {
                    title, children, ..
                } => Entry::Submenu(title.clone(), self.folder_entries(children, cx)),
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

    fn open_folder(
        &mut self,
        id: BookmarkId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(BookmarkNode::Folder { children, .. }) = self.bookmarks.borrow().get(id).cloned()
        else {
            return;
        };
        let entries = self.folder_entries(&children, cx);
        self.show_chrome_menu_at(entries, position, window, cx);
    }

    fn open_bookmark_editor(
        &mut self,
        kind: EditorKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, url) = match kind {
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
        self.bookmark_editor = Some(BookmarkEditor {
            kind,
            name,
            url,
            error: None,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn save_bookmark_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.bookmark_editor else {
            return;
        };
        let title = editor.name.read(cx).value().to_string();
        let url = editor
            .url
            .as_ref()
            .map(|url| url.read(cx).value().to_string());
        let result = match editor.kind {
            EditorKind::Edit(id) => self.bookmarks.borrow_mut().edit(id, url.as_deref(), &title),
            EditorKind::NewBookmark { folder } => match url.as_deref().map(str::trim) {
                Some(url) if !url.is_empty() => {
                    self.bookmarks
                        .borrow_mut()
                        .add_bookmark(folder, url, &title);
                    Ok(())
                }
                _ => Err("A bookmark needs a URL."),
            },
            EditorKind::NewFolder { parent } => {
                if title.trim().is_empty() {
                    Err("A folder needs a name.")
                } else {
                    self.bookmarks.borrow_mut().add_folder(parent, &title);
                    Ok(())
                }
            }
        };
        match result {
            Ok(()) => {
                self.close_bookmark_editor(window, cx);
                cx.refresh_windows();
            }
            Err(error) => {
                if let Some(editor) = &mut self.bookmark_editor {
                    editor.error = Some(error.into());
                }
                cx.notify();
            }
        }
        self.sync_location_bar(cx);
    }

    fn close_bookmark_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bookmark_editor.take().is_some() {
            window.focus(&self.page_focus, cx);
            cx.notify();
        }
    }

    /// Whether the bookmarks bar shows, as the settings say, when there are bookmarks to show in it.
    /// Whether the settings say to show the bookmarks bar now. It shows when there are no bookmarks too, as Ladybird's
    /// does, with a hint of what it is for.
    pub(super) fn shows_bookmarks_bar(&self) -> bool {
        match self.appearance_settings.show_bookmarks_bar {
            ShowBookmarksBar::Always => true,
            ShowBookmarksBar::Never => false,
            ShowBookmarksBar::OnNewTabPage => self.active_tab_is_new_tab_page(),
            ShowBookmarksBar::OnHover => self.bookmarks_bar_hovered,
        }
    }

    /// Changes when the bookmarks bar shows, in the settings, which tell the browser back.
    pub(super) fn set_show_bookmarks_bar(&mut self, show: ShowBookmarksBar) {
        if let Some(engine) = &self.engine {
            engine.set_show_bookmarks_bar(show);
        }
    }

    /// Takes away the bookmarks bar that floats over the page, unless a menu that opened from it keeps it.
    pub(super) fn end_bookmarks_bar_hover(&mut self, cx: &mut Context<Self>) {
        if !self.bookmarks_bar_hovered || self.page_popup_is_open() {
            return;
        }
        self.bookmarks_bar_hovered = false;
        cx.notify();
    }

    /// The bookmarks bar floating over the page while the pointer is over the toolbar or the bar, when the settings say to
    /// show it on hover. The rest of the page under it notices the pointer leave, which GPUI does not hear over the page's
    /// native view.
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
        vec![
            div()
                .id("bookmarks-bar-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_move(end_hover)
                .into_any_element(),
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .shadow_md()
                .occlude()
                .child(bar)
                .into_any_element(),
        ]
    }

    fn render_bookmark_item(
        &self,
        node: &BookmarkNode,
        index: usize,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = node.id();
        let title: SharedString = match node {
            BookmarkNode::Bookmark { url, title, .. } if title.is_empty() => url.clone(),
            _ => node.title().clone(),
        };
        let icon: AnyElement = match node {
            BookmarkNode::Folder { .. } => Icon::new(IconName::Folder)
                .size(px(14.))
                .text_color(theme.muted_text)
                .into_any_element(),
            BookmarkNode::Bookmark { url, .. } => {
                // The bookmark shows the favicon of a tab that has its page open.
                let favicon = self
                    .tabs
                    .iter()
                    .find(|tab| tab.url == *url)
                    .and_then(|tab| tab.favicon.clone());
                match favicon {
                    Some(favicon) => img(favicon).size(px(14.)).flex_none().into_any_element(),
                    None => {
                        let initial: SharedString = title
                            .chars()
                            .find(|c| c.is_alphanumeric())
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "\u{2022}".into())
                            .into();
                        div()
                            .size(px(14.))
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
                }
            }
        };
        let is_folder = node.is_folder();
        let url = match node {
            BookmarkNode::Bookmark { url, .. } => Some(url.to_string()),
            BookmarkNode::Folder { .. } => None,
        };
        let dragged = DraggedBookmark {
            id,
            title: title.clone(),
            theme,
        };

        div()
            .id(("bookmark", index))
            .flex_none()
            .max_w(px(180.))
            .h(px(24.))
            .px_1p5()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded_md()
            .cursor_pointer()
            .text_color(theme.text)
            .hover(|this| this.bg(theme.hover))
            .child(icon)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(title),
            )
            .on_drag(dragged, |dragged, _, _, cx| {
                cx.new(|_| DraggedBookmark {
                    id: dragged.id,
                    title: dragged.title.clone(),
                    theme: dragged.theme,
                })
            })
            .drag_over::<DraggedBookmark>(move |style, _, _, _| {
                if is_folder {
                    style.bg(theme.accent.opacity(0.25))
                } else {
                    style.border_l_2().border_color(theme.accent)
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedBookmark, _, cx| {
                cx.stop_propagation();
                if is_folder {
                    this.bookmarks.borrow_mut().move_into(dragged.id, Some(id));
                } else {
                    this.bookmarks.borrow_mut().move_before(dragged.id, id);
                }
                cx.refresh_windows();
            }))
            .on_click(cx.listener({
                let url = url.clone();
                move |this, event: &gpui::ClickEvent, window, cx| match &url {
                    Some(url) => this.open_bookmark(url, event.modifiers().platform, window, cx),
                    None => {
                        // The folder's menu opens under it, at the bottom of the bar.
                        let x = window.mouse_position().x - px(12.);
                        let y = this.bookmarks_bar_bounds.get().bottom();
                        this.open_folder(id, point(x, y), window, cx)
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| match &url {
                    Some(url) => this.open_bookmark(url, true, window, cx),
                    None => this.open_all_in_tabs(id, window, cx),
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_bookmark_menu(id, window, cx)
                }),
            )
            .into_any_element()
    }

    /// The bookmarks bar, while it shows.
    pub(super) fn render_bookmarks_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.shows_bookmarks_bar() {
            return None;
        }
        let nodes = self.bookmarks.borrow().items().to_vec();
        let items: Vec<AnyElement> = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| self.render_bookmark_item(node, index, theme, cx))
            .collect();
        let is_empty = items.is_empty();
        let bar = div()
            .id("bookmarks-bar")
            .debug_selector(|| "bookmarks-bar".into())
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
            .child(
                gpui::canvas(
                    {
                        let bounds = self.bookmarks_bar_bounds.clone();
                        move |area, _, _| bounds.set(area)
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(items)
            .when(is_empty, |this| {
                this.child(
                    div()
                        .debug_selector(|| "bookmarks-bar-hint".into())
                        .px_1()
                        .text_color(theme.muted_text)
                        .child("Bookmarks you add with \u{2606} in the location bar show here"),
                )
            })
            // The rest of the bar takes a bookmark to the end of it.
            .child(
                div()
                    .id("bookmarks-bar-end")
                    .flex_1()
                    .h_full()
                    .drag_over::<DraggedBookmark>(move |style, _, _, _| {
                        style.border_l_2().border_color(theme.accent)
                    })
                    .on_drop(cx.listener(|this, dragged: &DraggedBookmark, _, cx| {
                        this.bookmarks.borrow_mut().move_into(dragged.id, None);
                        cx.refresh_windows();
                    })),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.show_bookmarks_bar_menu(window, cx)),
            );
        Some(bar.into_any_element())
    }

    /// The dialog that adds or edits a bookmark or folder, over a scrim that dims the window.
    pub(super) fn render_bookmark_editor(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.bookmark_editor.as_ref()?;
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
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                                this.close_bookmark_editor(window, cx)
                            }))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(heading),
                            )
                            .child(label("Name"))
                            .child(Input::new(&editor.name).h(px(30.)))
                            .when_some(editor.url.as_ref(), |this, url| {
                                this.child(label("URL")).child(Input::new(url).h(px(30.)))
                            })
                            .when_some(editor.error.clone(), |this, error| {
                                this.child(
                                    div()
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
                                            .label("Cancel")
                                            .ghost()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_bookmark_editor(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("bookmark-save")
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
