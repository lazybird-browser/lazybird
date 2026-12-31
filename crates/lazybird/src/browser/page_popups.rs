use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use gpui::{
    Anchor, AnyElement, App, Bounds, Context, DismissEvent, Entity, Focusable as _, Image, Pixels,
    Point, SharedString, Subscription, Task, WeakEntity, Window, anchored, deferred, div,
    prelude::*, px,
};
use gpui_component::{
    Icon,
    menu::{PopupMenu, PopupMenuItem},
};

use super::{Browser, bookmarks_bar::FolderMenu, extension_menus::ExtensionItems};
use crate::{
    engine::{SelectDropdown, SelectItem, TabId},
    native_menu::{MenuItem, NativeMenu},
    profile::downloads_directory,
    theme::Theme,
};

const POPUP_PRIORITY: usize = 2;
/// Above every submenu of the menu under it. gpui-component gives a submenu 101 and each deeper one 1 more, and GPUI
/// allows fewer than 10 levels.
const STACKED_POPUP_PRIORITY: usize = 120;
const NOTICE_DURATION: Duration = Duration::from_secs(6);

static NEXT_POPUP_ID: AtomicU64 = AtomicU64::new(0);

pub(super) struct PagePopup {
    id: u64,
    kind: PagePopupKind,
    presentation: Presentation,
    /// The position of the `anchor` corner of the menu, in window coordinates.
    position: Point<Pixels>,
    anchor: Anchor,
    /// The bounds of the drawn menu in the last paint, without its submenus, in window coordinates.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    takes_focus: bool,
    contents: MenuContents,
    /// All the entries of `contents`. Tests and the automation channel read these entries and pick from them.
    entries: Rc<Vec<Entry>>,
    /// The menu whose row opened this one. It stays on screen, and takes over again when this one closes without a
    /// choice.
    under: Option<Box<PagePopup>>,
    /// The bookmarks that the menu shows, for the menu of a folder.
    pub(super) folder_menu: Option<FolderMenu>,
}

pub(super) struct MenuContents {
    /// Those of the browser.
    pub entries: Vec<Entry>,
    /// `None` for a menu that extensions add nothing to.
    pub extensions: Option<ExtensionItems>,
}

impl MenuContents {
    fn all_entries(&self) -> Vec<Entry> {
        match &self.extensions {
            Some(extensions) => extensions.add_to(&self.entries),
            None => self.entries.clone(),
        }
    }
}

impl From<Vec<Entry>> for MenuContents {
    fn from(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            extensions: None,
        }
    }
}

enum Presentation {
    Drawn {
        menu: Entity<PopupMenu>,
        _dismissed: Subscription,
    },
    /// The system's menu, which closes when this is dropped.
    Native {
        menu: NativeMenu,
        /// A chosen item names its handler by the index.
        handlers: Rc<RefCell<Vec<Handler>>>,
    },
}

/// Where the menu shows.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Placement {
    /// At the pointer, as the system's menus open. On macOS, such a menu is the system's menu.
    Pointer,
    /// Next to the control that opened it.
    Anchored {
        anchor: Anchor,
        min_width: Option<Pixels>,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) enum PagePopupKind {
    ContextMenu,
    /// Also the suggestions of a text field. The page must get the user's pick, or no pick, for `request`.
    Select {
        tab: TabId,
        request: u64,
    },
}

pub(super) struct Notice {
    message: SharedString,
    path: Option<PathBuf>,
    _dismiss: Task<()>,
}

pub(super) type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
pub(super) type OnSubmenuBuild = Rc<dyn Fn(&Entity<PopupMenu>)>;
pub(super) type RenderRow = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// Whether the user holds the key that opens a page in a new tab while they choose an item.
pub(super) fn chosen_for_new_tab(window: &Window, cx: &App) -> bool {
    // A test's keys are GPUI's alone.
    let held = (!cx.is_test())
        .then(crate::native_menu::held_modifiers)
        .flatten();
    held.unwrap_or_else(|| window.modifiers()).secondary(cx)
}

/// Callers can add separators freely. `build_menu` leaves out the separators at either end and the separators next to
/// each other.
pub(super) enum Entry {
    Item {
        label: SharedString,
        enabled: bool,
        checked: bool,
        /// The item shows the key binding of this action. A click runs `on_click` and does not dispatch the action.
        shortcut: Option<Box<dyn gpui::Action>>,
        /// Draws the item in place of its label, from the icon's place on. The system's menu shows the label.
        row: Option<RenderRow>,
        /// Drawn at the end of the item, where the others have their shortcut. The system's menu shows none.
        trailing: Option<RenderRow>,
        /// A drawn menu shows the check mark of a checked item in its place.
        image: Option<Arc<Image>>,
        on_click: Handler,
    },
    Submenu {
        label: SharedString,
        image: Option<Arc<Image>>,
        /// The system's menu shows no icon.
        icon: Option<Box<Icon>>,
        /// Drawn over the item. The system's menu shows none.
        overlay: Option<RenderRow>,
        /// Gets the submenu each time a drawn menu builds it.
        on_build: Option<OnSubmenuBuild>,
        entries: Vec<Entry>,
    },
    Label(SharedString),

    Custom(RenderRow),
    Separator,
}

impl Clone for Entry {
    fn clone(&self) -> Self {
        match self {
            Self::Item {
                label,
                enabled,
                checked,
                shortcut,
                row,
                trailing,
                image,
                on_click,
            } => Self::Item {
                label: label.clone(),
                enabled: *enabled,
                checked: *checked,
                shortcut: shortcut.as_ref().map(|action| action.boxed_clone()),
                row: row.clone(),
                trailing: trailing.clone(),
                image: image.clone(),
                on_click: on_click.clone(),
            },
            Self::Submenu {
                label,
                image,
                icon,
                overlay,
                on_build,
                entries,
            } => Self::Submenu {
                label: label.clone(),
                image: image.clone(),
                icon: icon.clone(),
                overlay: overlay.clone(),
                on_build: on_build.clone(),
                entries: entries.clone(),
            },
            Self::Label(label) => Self::Label(label.clone()),
            Self::Custom(render) => Self::Custom(render.clone()),
            Self::Separator => Self::Separator,
        }
    }
}

impl Entry {
    pub(super) fn item(label: impl Into<SharedString>, on_click: Handler) -> Self {
        Self::Item {
            label: label.into(),
            enabled: true,
            checked: false,
            shortcut: None,
            row: None,
            trailing: None,
            image: None,
            on_click,
        }
    }

    pub(super) fn submenu(label: impl Into<SharedString>, entries: Vec<Entry>) -> Self {
        Self::Submenu {
            label: label.into(),
            image: None,
            icon: None,
            overlay: None,
            on_build: None,
            entries,
        }
    }

    pub(super) fn enabled(mut self, value: bool) -> Self {
        if let Self::Item { enabled, .. } = &mut self {
            *enabled = value;
        }
        self
    }

    pub(super) fn checked(mut self, value: bool) -> Self {
        if let Self::Item { checked, .. } = &mut self {
            *checked = value;
        }
        self
    }

    pub(super) fn image(mut self, value: Option<Arc<Image>>) -> Self {
        if let Self::Item { image, .. } | Self::Submenu { image, .. } = &mut self {
            *image = value;
        }
        self
    }

    pub(super) fn shortcut(mut self, action: impl gpui::Action) -> Self {
        if let Self::Item { shortcut, .. } = &mut self {
            *shortcut = Some(Box::new(action));
        }
        self
    }

    pub(super) fn trailing(mut self, render: RenderRow) -> Self {
        if let Self::Item { trailing, .. } = &mut self {
            *trailing = Some(render);
        }
        self
    }

    pub(super) fn row(mut self, render: RenderRow) -> Self {
        if let Self::Item { row, .. } = &mut self {
            *row = Some(render);
        }
        self
    }

    pub(super) fn icon(mut self, value: Icon) -> Self {
        if let Self::Submenu { icon, .. } = &mut self {
            *icon = Some(Box::new(value));
        }
        self
    }

    pub(super) fn overlay(mut self, render: RenderRow) -> Self {
        if let Self::Submenu { overlay, .. } = &mut self {
            *overlay = Some(render);
        }
        self
    }

    pub(super) fn on_build(mut self, handler: OnSubmenuBuild) -> Self {
        if let Self::Submenu { on_build, .. } = &mut self {
            *on_build = Some(handler);
        }
        self
    }
}

impl PagePopup {
    pub(super) fn entries(&self) -> Rc<Vec<Entry>> {
        self.entries.clone()
    }

    /// The caller rebuilt the parts of the menu that changed.
    pub(super) fn set_entries(&mut self, entries: Vec<Entry>) {
        self.contents = entries.clone().into();
        self.entries = Rc::new(entries);
    }

    pub(super) fn extension_items_mut(&mut self) -> Option<&mut ExtensionItems> {
        self.contents.extensions.as_mut()
    }

    /// `None` for the system's menu.
    fn render(&self, selector: &'static str, priority: usize) -> Option<AnyElement> {
        let Presentation::Drawn { menu, .. } = &self.presentation else {
            return None;
        };
        let bounds = self.bounds.clone();
        Some(
            deferred(
                anchored()
                    .anchor(self.anchor)
                    .position(self.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .on_children_prepainted(move |children, _, _| {
                                bounds.set(children.first().copied().unwrap_or_default())
                            })
                            .debug_selector(move || selector.into())
                            .child(menu.clone()),
                    ),
            )
            .with_priority(priority)
            .into_any_element(),
        )
    }
}

impl Browser {
    pub(super) fn notice_message(&self) -> Option<&str> {
        self.notice.as_ref().map(|notice| notice.message.as_ref())
    }

    /// `None` when no menu is open, or when the menu is not the options of a page.
    pub(super) fn page_popup_tab(&self) -> Option<TabId> {
        match self.page_popup.as_ref()?.kind {
            PagePopupKind::Select { tab, .. } => Some(tab),
            PagePopupKind::ContextMenu => None,
        }
    }

    /// The menu opens at the pointer.
    pub(super) fn show_chrome_menu(
        &mut self,
        contents: impl Into<MenuContents>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = window.mouse_position();
        self.show_chrome_menu_at_pointer(contents, position, window, cx);
    }

    /// The menu opens at the pointer, over the open menu.
    pub(super) fn show_chrome_menu_over_open_menu(
        &mut self,
        contents: impl Into<MenuContents>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let under = self.page_popup.take();
        self.show_chrome_menu(contents, window, cx);
        if let Some(popup) = &mut self.page_popup {
            popup.under = under.map(Box::new);
        }
    }

    /// The menu opens as at the pointer, but at `position`, where the pointer was when the user asked for the menu.
    pub(super) fn show_chrome_menu_at_pointer(
        &mut self,
        contents: impl Into<MenuContents>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_page_popup(
            PagePopupKind::ContextMenu,
            contents,
            position,
            Placement::Pointer,
            true,
            window,
            cx,
        );
    }

    /// `position` is the top left corner of the menu, in window coordinates.
    pub(super) fn show_chrome_menu_at(
        &mut self,
        entries: Vec<Entry>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_page_popup(
            PagePopupKind::ContextMenu,
            entries,
            position,
            Placement::Anchored {
                anchor: Anchor::TopLeft,
                min_width: None,
            },
            true,
            window,
            cx,
        );
    }

    /// The `anchor` corner of the menu is at `position`, in window coordinates.
    pub(super) fn show_chrome_menu_anchored(
        &mut self,
        entries: Vec<Entry>,
        position: Point<Pixels>,
        anchor: Anchor,
        min_width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PopupMenu> {
        self.show_page_popup(
            PagePopupKind::ContextMenu,
            entries,
            position,
            Placement::Anchored {
                anchor,
                min_width: Some(min_width),
            },
            true,
            window,
            cx,
        );
        self.open_page_popup_menu()
            .cloned()
            .expect("an anchored menu is drawn, and it was just shown")
    }

    /// `None` also when the open menu is the system's menu.
    pub(super) fn open_page_popup_menu(&self) -> Option<&Entity<PopupMenu>> {
        match &self.page_popup.as_ref()?.presentation {
            Presentation::Drawn { menu, .. } => Some(menu),
            Presentation::Native { .. } => None,
        }
    }

    pub(super) fn show_select_dropdown(
        &mut self,
        tab: TabId,
        dropdown: SelectDropdown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let (x, y, width, height) = dropdown.rect;
        let position = self.page_to_window(tab, x, y + height);
        let shown = self.active_tab == Some(tab)
            || self.extension_popup_tab() == Some(tab)
            || self.shown_extension_sidebar_tab() == Some(tab);
        let (Some(position), true) = (position, shown) else {
            engine.select_dropdown_closed(tab, dropdown.request, None);
            return;
        };
        let scale_factor = window.scale_factor();

        let request = dropdown.request;
        let browser = cx.entity().downgrade();
        let pick = |id: u32| -> Handler {
            let browser = browser.clone();
            Rc::new(move |_, cx| {
                browser
                    .update(cx, |this, cx| this.pick_select_item(request, id, cx))
                    .ok();
            })
        };

        let entries: Vec<Entry> = dropdown
            .items
            .iter()
            .map(|item| match item {
                SelectItem::Option {
                    id,
                    label,
                    selected,
                    disabled,
                    in_group,
                } => {
                    let label = if *in_group {
                        format!("    {label}")
                    } else {
                        label.clone()
                    };
                    Entry::item(label, pick(*id))
                        .enabled(!disabled)
                        .checked(*selected)
                }
                SelectItem::Group(label) => Entry::Label(label.clone().into()),
                SelectItem::Separator => Entry::Separator,
                SelectItem::Suggestion {
                    id, label, value, ..
                } => {
                    let text = if label.is_empty() || label == value {
                        value.clone()
                    } else {
                        format!("{value} — {label}")
                    };
                    Entry::item(text, pick(*id))
                }
            })
            .collect();

        // The user continues to type in the text field while its suggestions show. So the suggestions do not take the
        // focus.
        let takes_focus = !dropdown.is_suggestions();
        self.show_page_popup(
            PagePopupKind::Select { tab, request },
            entries,
            position,
            Placement::Anchored {
                anchor: Anchor::TopLeft,
                min_width: Some(px(width / scale_factor)),
            },
            takes_focus,
            window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn show_page_popup(
        &mut self,
        kind: PagePopupKind,
        contents: impl Into<MenuContents>,
        position: Point<Pixels>,
        placement: Placement,
        takes_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A new request replaces the open menu. If the same tab asks for options again, its page already closed the old
        // request. So the old request gets no answer. In other cases, the old request gets an answer with no pick.
        if let Some(previous) = self.page_popup.take()
            && let PagePopupKind::Select { tab, request } = previous.kind
            && !matches!(kind, PagePopupKind::Select { tab: new_tab, .. } if new_tab == tab)
            && let Some(engine) = &self.engine
        {
            engine.select_dropdown_closed(tab, request, None);
        }

        let id = NEXT_POPUP_ID.fetch_add(1, Ordering::Relaxed);
        let contents = contents.into();
        let entries = contents.all_entries();
        let kept_entries = Rc::new(entries.clone());
        let (anchor, min_width) = match placement {
            Placement::Pointer => (Anchor::TopLeft, None),
            Placement::Anchored { anchor, min_width } => (anchor, min_width),
        };
        let native = (placement == Placement::Pointer && !cx.is_test())
            .then(|| self.show_native_menu(id, &entries, position, window, cx))
            .flatten();
        let presentation = match native {
            Some((menu, handlers)) => Presentation::Native { menu, handlers },
            None => {
                // The focus goes back there when the menu closes.
                let opener_focus = self
                    .tab_view_focus(cx)
                    .unwrap_or_else(|| self.page_focus.clone());
                let is_select = matches!(kind, PagePopupKind::Select { .. });
                let browser = cx.entity().downgrade();
                let menu = PopupMenu::build(window, cx, move |mut menu, window, cx| {
                    menu = menu.action_context(opener_focus);
                    if placement == Placement::Pointer {
                        menu = menu.priority(STACKED_POPUP_PRIORITY);
                    }
                    if let Some(min_width) = min_width {
                        menu = menu.min_w(min_width);
                    }
                    // A picker opens with its chosen option highlighted. A context menu opens with nothing highlighted.
                    menu.set_opens_on_checked_item(is_select);
                    build_menu(menu, entries, &browser, window, cx)
                });
                let dismissed =
                    cx.subscribe_in(&menu, window, move |_, _, _: &DismissEvent, window, cx| {
                        // A press outside dismisses the menu under this one too. That menu ignores it while this one
                        // is open, so this one closes only after both events.
                        cx.defer_in(window, move |this, window, cx| {
                            this.page_popup_dismissed(id, window, cx)
                        });
                    });
                if takes_focus {
                    window.focus(&menu.focus_handle(cx), cx);
                }
                Presentation::Drawn {
                    menu,
                    _dismissed: dismissed,
                }
            }
        };
        self.page_popup = Some(PagePopup {
            id,
            kind,
            presentation,
            position,
            anchor,
            bounds: Rc::default(),
            takes_focus,
            contents,
            entries: kept_entries,
            under: None,
            folder_menu: None,
        });
        cx.notify();
    }

    /// Replaces the entries of the menu or submenu, and keeps the keyboard in it.
    pub(super) fn rebuild_menu(
        menu: &Entity<PopupMenu>,
        entries: Vec<Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let browser = cx.entity().downgrade();
        let focus = menu.focus_handle(cx);
        // An open submenu can have the focus, and it goes away.
        let had_focus = focus.contains_focused(window, cx);
        menu.update(cx, |menu, cx| {
            menu.rebuild(window, cx, |menu, window, cx| {
                build_menu(menu, entries, &browser, window, cx)
            })
        });
        if had_focus {
            window.focus(&focus, cx);
        }
    }

    /// Shows the entries that the contents of the open menu have now.
    pub(super) fn update_page_popup_entries(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let browser = cx.entity().downgrade();
        let Some(popup) = &mut self.page_popup else {
            return;
        };
        let entries = popup.contents.all_entries();
        match &mut popup.presentation {
            Presentation::Native { menu, handlers } => {
                let mut new_handlers = Vec::new();
                let Some(items) = native_items(&entries, &mut new_handlers) else {
                    return;
                };
                if !menu.update(items) {
                    return;
                }
                *handlers.borrow_mut() = new_handlers;
            }
            Presentation::Drawn { menu, .. } => {
                let entries = entries.clone();
                menu.update(cx, |menu, cx| {
                    menu.rebuild(window, cx, |menu, window, cx| {
                        build_menu(menu, entries, &browser, window, cx)
                    })
                });
                // An open submenu had the focus, and it is gone.
                if popup.takes_focus {
                    window.focus(&menu.focus_handle(cx), cx);
                }
            }
        }
        popup.entries = Rc::new(entries);
        cx.notify();
    }

    /// Shows the images that the contents of the open menu have now. An open submenu stays open.
    pub(super) fn update_page_popup_images(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = &mut self.page_popup else {
            return;
        };
        let entries = popup.contents.all_entries();
        match &mut popup.presentation {
            Presentation::Native { menu, .. } => {
                if let Some(items) = native_items(&entries, &mut Vec::new()) {
                    menu.update(items);
                }
            }
            Presentation::Drawn { menu, .. } => show_images(menu, &entries, cx),
        }
        popup.entries = Rc::new(entries);
        cx.notify();
    }

    /// Returns `None` where the system's menu cannot show the entries, for example a slider, or where there is no
    /// system's menu.
    fn show_native_menu(
        &mut self,
        id: u64,
        entries: &[Entry],
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(NativeMenu, Rc<RefCell<Vec<Handler>>>)> {
        let mut handlers = Vec::new();
        let items = native_items(entries, &mut handlers)?;
        let (menu, chosen) = NativeMenu::show(window, items, position, self.theme.is_dark)?;
        let handlers = Rc::new(RefCell::new(handlers));
        let shown_handlers = handlers.clone();
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await.ok().flatten();
            let is_open = this
                .update_in(cx, |this, window, cx| {
                    this.release_buttons_taken_by_menu(window);
                    // The menu can close because the window closed it, for example for another menu.
                    if this.page_popup.as_ref().is_none_or(|popup| popup.id != id) {
                        return false;
                    }
                    if chosen.is_some() {
                        this.close_menu_under(window, cx);
                    }
                    this.page_popup_dismissed(id, window, cx);
                    true
                })
                .unwrap_or(false);
            let handler = chosen.and_then(|index| handlers.borrow().get(index).cloned());
            if let (true, Some(handler)) = (is_open, handler) {
                cx.update(|window, cx| handler(window, cx)).ok();
            }
        })
        .detach();
        Some((menu, shown_handlers))
    }

    fn pick_select_item(&mut self, request: u64, id: u32, cx: &mut Context<Self>) {
        let Some(popup) = self.page_popup.take() else {
            return;
        };
        match popup.kind {
            PagePopupKind::Select {
                tab,
                request: popup_request,
            } if popup_request == request => {
                if let Some(engine) = &self.engine {
                    engine.select_dropdown_closed(tab, request, Some(id));
                }
            }
            _ => self.page_popup = Some(popup),
        }
        cx.notify();
    }

    /// The menu `id` closed itself. The menu under it is the open one again.
    fn page_popup_dismissed(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.page_popup.as_mut().filter(|popup| popup.id == id) else {
            return;
        };
        let Some(under) = popup.under.take() else {
            self.close_page_popup(cx);
            return;
        };
        if let Presentation::Drawn { menu, .. } = &under.presentation {
            window.focus(&menu.focus_handle(cx), cx);
        }
        self.page_popup = Some(*under);
        cx.notify();
    }

    /// The user chose an item of the open menu, so the menu under it closes too.
    fn close_menu_under(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let under = self
            .page_popup
            .as_mut()
            .and_then(|popup| popup.under.take());
        if under.is_some() {
            // The system's menu takes no focus, so the closed menu can still have it.
            window.focus(&self.page_focus, cx);
            cx.notify();
        }
    }

    /// Closes the menu under it too. If the menu shows the options of a page, the page gets an answer with no pick.
    pub(super) fn close_page_popup(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = self.page_popup.take() else {
            return;
        };
        if let (PagePopupKind::Select { tab, request }, Some(engine)) = (popup.kind, &self.engine) {
            engine.select_dropdown_closed(tab, request, None);
        }
        cx.notify();
    }

    /// The page closed its own request. So the page gets no answer.
    pub(super) fn page_closed_select_dropdown(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self
            .page_popup
            .as_ref()
            .is_some_and(|popup| matches!(popup.kind, PagePopupKind::Select { tab: popup_tab, .. } if popup_tab == tab))
        {
            self.page_popup = None;
            cx.notify();
        }
    }

    /// The bounds of the open menu, without its submenus.
    pub(super) fn page_popup_bounds(&self) -> Option<Bounds<Pixels>> {
        self.page_popup.as_ref().map(|popup| popup.bounds.get())
    }

    pub(super) fn page_popup_is_open(&self) -> bool {
        self.page_popup.is_some()
    }

    pub(super) fn choose_save_path(
        &mut self,
        request: u64,
        suggested_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };

        let directory = suggested_path
            .parent()
            .filter(|_| suggested_path.is_absolute())
            .map(Path::to_path_buf)
            .or_else(downloads_directory)
            .unwrap_or_else(|| PathBuf::from("/"));
        let name = suggested_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let chosen = cx.prompt_for_new_path(&directory, name.as_deref());
        cx.spawn_in(window, async move |_, _| {
            let path = match chosen.await {
                Ok(Ok(path)) => path,
                Ok(Err(error)) => {
                    log::error!("Unable to ask where to save a download: {error:#}");
                    None
                }
                Err(_) => None,
            };
            engine.save_path_chosen(request, path.as_deref());
        })
        .detach();
    }

    pub(super) fn show_notice(
        &mut self,
        message: impl Into<SharedString>,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismiss = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(NOTICE_DURATION).await;
            this.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            })
            .ok();
        });
        self.notice = Some(Notice {
            message: message.into(),
            path,
            _dismiss: dismiss,
        });
        cx.notify();
    }

    pub(super) fn render_page_popup(&self) -> Option<AnyElement> {
        let popup = self.page_popup.as_ref()?;
        let Some(under) = &popup.under else {
            return popup.render("page-popup", POPUP_PRIORITY);
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .children(under.render("page-popup-under", POPUP_PRIORITY))
                .child(
                    // The menu under this one gets no clicks, and keeps its open submenu while the pointer crosses it.
                    deferred(div().absolute().inset_0().occlude())
                        .with_priority(STACKED_POPUP_PRIORITY - 1),
                )
                .children(popup.render("page-popup", STACKED_POPUP_PRIORITY))
                .into_any_element(),
        )
    }

    pub(super) fn render_notice(&self, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notice = self.notice.as_ref()?;
        let path = notice.path.clone();
        Some(
            div()
                .id("notice")
                .absolute()
                .right_3()
                .bottom_3()
                .max_w(px(420.))
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(theme.status)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .occlude()
                .child(
                    div()
                        .debug_selector(|| "notice-message".into())
                        .flex_1()
                        .min_w_0()
                        .child(notice.message.clone()),
                )
                .when_some(path, |this, path| {
                    this.child(
                        div()
                            .id("notice-show-in-finder")
                            .flex_none()
                            .text_color(theme.accent)
                            // An exception to the arrow cursor of the browser's controls: this looks like a link.
                            .cursor_pointer()
                            .child(crate::platform_text::SHOW_IN_FILE_MANAGER)
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
                })
                .child(
                    div()
                        .id("notice-close")
                        .flex_none()
                        .text_color(theme.muted_text)
                        .child("✕")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}

fn build_menu(
    mut menu: PopupMenu,
    entries: Vec<Entry>,
    browser: &WeakEntity<Browser>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let mut pending_separator = false;
    for entry in entries {
        // `PopupMenu::separator` leaves out a separator at the start and a separator after another. So this code only
        // has to drop the separators at the end.
        if !matches!(entry, Entry::Separator) && std::mem::take(&mut pending_separator) {
            menu = menu.separator();
        }
        match entry {
            Entry::Separator => pending_separator = true,
            Entry::Label(label) => menu = menu.label(label),
            Entry::Custom(render) => {
                menu = menu.item(PopupMenuItem::element(move |window, cx| render(window, cx)));
            }
            Entry::Submenu {
                label,
                image,
                icon,
                overlay,
                on_build,
                entries,
            } => {
                let submenu = PopupMenu::build(window, cx, |menu, window, cx| {
                    build_menu(menu, entries, browser, window, cx)
                });
                if let Some(on_build) = on_build {
                    on_build(&submenu);
                }
                let mut item = PopupMenuItem::submenu(label, submenu);
                if let Some(icon) = icon.map(|icon| *icon).or(image.map(menu_image)) {
                    item = item.icon(icon);
                }
                if let Some(render) = overlay {
                    item = item.overlay(render);
                }
                menu = menu.item(item);
            }
            Entry::Item {
                label,
                enabled,
                checked,
                shortcut,
                row,
                trailing,
                image,
                on_click,
            } => {
                let mut item = match (row, trailing) {
                    // The empty icon makes every item of the menu leave a place for an icon.
                    (Some(render), _) => {
                        PopupMenuItem::element(move |window, cx| render(window, cx))
                            .icon(Icon::empty())
                            .accessibility_label(label)
                    }
                    (None, Some(render)) => PopupMenuItem::element({
                        let label = label.clone();
                        move |window, cx| {
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(label.clone())
                                .child(render(window, cx))
                        }
                    })
                    .accessibility_label(label),
                    (None, None) => PopupMenuItem::new(label),
                };
                item = item.disabled(!enabled).checked(checked).on_click({
                    let browser = browser.clone();
                    move |_, window, cx| {
                        browser
                            .update(cx, |this, cx| this.close_menu_under(window, cx))
                            .ok();
                        on_click(window, cx)
                    }
                });
                if let Some(image) = image.filter(|_| !checked) {
                    item = item.icon(menu_image(image));
                }
                if let Some(action) = shortcut {
                    item = item.action(action);
                }
                menu = menu.item(item);
            }
        }
    }
    menu
}

/// As large as a bookmark's icon in a menu, and centered on the narrower place that a menu has for an icon.
fn menu_image(image: Arc<Image>) -> Icon {
    Icon::image(image).size(px(14.)).mx(px(-1.))
}

/// `menu` is what `build_menu` made of the same entries without their images.
fn show_images(menu: &Entity<PopupMenu>, entries: &[Entry], cx: &mut App) {
    let mut submenus = Vec::new();
    menu.update(cx, |menu, cx| {
        let items = menu
            .items_mut()
            .iter_mut()
            .filter(|item| !matches!(item, PopupMenuItem::Separator));
        let entries = entries
            .iter()
            .filter(|entry| !matches!(entry, Entry::Separator));
        for (item, entry) in items.zip(entries) {
            match (item, entry) {
                (
                    PopupMenuItem::Item {
                        icon,
                        checked: false,
                        ..
                    },
                    Entry::Item {
                        image: Some(image), ..
                    },
                ) => *icon = Some(menu_image(image.clone())),
                (
                    PopupMenuItem::Submenu { icon, menu, .. },
                    Entry::Submenu { image, entries, .. },
                ) => {
                    if let Some(image) = image {
                        *icon = Some(menu_image(image.clone()));
                    }
                    submenus.push((menu.clone(), entries));
                }
                _ => {}
            }
        }
        cx.notify();
    });
    for (submenu, entries) in submenus {
        show_images(&submenu, entries, cx);
    }
}

/// Returns `None` when an entry is something that only GPUI can draw. Each item's `index` is its handler's index in
/// `handlers`.
fn native_items(entries: &[Entry], handlers: &mut Vec<Handler>) -> Option<Vec<MenuItem>> {
    let mut items = Vec::new();
    for entry in entries {
        let item = match entry {
            // AppKit shows every separator. So leave out the separators at the start and the separators after another.
            Entry::Separator => match items.last() {
                None | Some(MenuItem::Separator) => continue,
                Some(_) => MenuItem::Separator,
            },
            Entry::Label(label) => MenuItem::Header(label.clone()),
            Entry::Custom(_) => return None,
            Entry::Submenu {
                label,
                image,
                entries,
                ..
            } => MenuItem::Submenu {
                title: label.clone(),
                image: image.clone(),
                items: native_items(entries, handlers)?,
            },
            // Mac menus that open at the pointer show no shortcuts, as in Ladybird's Mac frontend and Safari.
            Entry::Item {
                label,
                enabled,
                checked,
                shortcut: _,
                row: _,
                trailing: _,
                image,
                on_click,
            } => {
                handlers.push(on_click.clone());
                MenuItem::Action {
                    title: label.clone(),
                    enabled: *enabled,
                    checked: *checked,
                    image: image.clone(),
                    index: handlers.len() - 1,
                }
            }
        };
        items.push(item);
    }
    if matches!(items.last(), Some(MenuItem::Separator)) {
        items.pop();
    }
    Some(items)
}
