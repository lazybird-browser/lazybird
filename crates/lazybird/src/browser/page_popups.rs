use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use gpui::{
    Anchor, AnyElement, App, Context, DismissEvent, Entity, Focusable as _, KeyDownEvent, Pixels,
    Point, SharedString, Subscription, Task, Window, anchored, deferred, div, prelude::*, px,
};
use gpui_component::menu::{PopupMenu, PopupMenuItem};

use super::Browser;
use crate::{
    engine::{
        ContextMenu, ContextMenuAction, ContextMenuKind, EditCommand, Engine, ExtensionMenuItem,
        ExtensionMenuItemKind, MediaToggle, SelectDropdown, SelectItem, TabId,
    },
    native_menu::{MenuItem, NativeMenu},
    theme::Theme,
};

const NOTICE_DURATION: Duration = Duration::from_secs(6);
/// The speeds of media that the context menu offers, in hundredths of the normal speed, as in Firefox.
const PLAYBACK_RATES: [u32; 5] = [50, 100, 125, 150, 200];
/// After this pause, the typed text in a `<select>` starts again, as in a native picker.
const TYPEAHEAD_TIMEOUT: Duration = Duration::from_millis(1000);

static NEXT_POPUP_ID: AtomicU64 = AtomicU64::new(0);

pub(super) struct PagePopup {
    id: u64,
    kind: PagePopupKind,
    presentation: Presentation,
    /// The position of the `anchor` corner of the menu, in window coordinates.
    position: Point<Pixels>,
    anchor: Anchor,
    typed: String,
    typed_at: Option<Instant>,
    /// Tests and the automation channel read these entries and pick from them.
    entries: Rc<Vec<Entry>>,
}

enum Presentation {
    Drawn {
        menu: Entity<PopupMenu>,
        _dismissed: Subscription,
    },
    /// The system's menu, which closes when this is dropped.
    Native { _menu: NativeMenu },
}

/// Where the menu shows.
#[derive(Clone, Copy, PartialEq)]
enum Placement {
    /// At the pointer, as the system's menus open. On macOS, such a menu is the system's menu.
    Pointer,
    /// Next to the control that opened it.
    Anchored {
        anchor: Anchor,
        min_width: Option<Pixels>,
    },
}

#[derive(Clone, Copy, Debug)]
enum PagePopupKind {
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
pub(super) type RenderRow = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// Callers can add separators freely. `build_menu` leaves out the separators at either end and the separators next to
/// each other.
pub(super) enum Entry {
    Item {
        label: SharedString,
        enabled: bool,
        checked: bool,
        /// The item shows the key binding of this action. A click runs `on_click` and does not dispatch the action.
        shortcut: Option<Box<dyn gpui::Action>>,
        on_click: Handler,
    },
    Submenu(SharedString, Vec<Entry>),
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
                on_click,
            } => Self::Item {
                label: label.clone(),
                enabled: *enabled,
                checked: *checked,
                shortcut: shortcut.as_ref().map(|action| action.boxed_clone()),
                on_click: on_click.clone(),
            },
            Self::Submenu(label, entries) => Self::Submenu(label.clone(), entries.clone()),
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
            on_click,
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

    pub(super) fn shortcut(mut self, action: impl gpui::Action) -> Self {
        if let Self::Item { shortcut, .. } = &mut self {
            *shortcut = Some(Box::new(action));
        }
        self
    }
}

impl PagePopup {
    pub(super) fn entries(&self) -> Rc<Vec<Entry>> {
        self.entries.clone()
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

    pub(super) fn show_context_menu(
        &mut self,
        tab: TabId,
        context_menu: ContextMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let in_popup = self.extension_popup_tab() == Some(tab);
        if self.active_tab != Some(tab) && !in_popup {
            return;
        }
        let (x, y) = context_menu.position;
        let Some(position) = self.page_to_window(tab, x, y) else {
            return;
        };
        let (can_go_back, can_go_forward) = self
            .active_tab()
            .filter(|_| !in_popup)
            .map_or((false, false), |tab| (tab.can_go_back, tab.can_go_forward));

        let entries =
            context_menu_entries(&context_menu, can_go_back, can_go_forward, &engine, tab);
        self.show_page_popup(
            PagePopupKind::ContextMenu,
            entries,
            position,
            Placement::Pointer,
            true,
            window,
            cx,
        );
    }

    /// The menu opens at the pointer.
    pub(super) fn show_chrome_menu(
        &mut self,
        entries: Vec<Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = window.mouse_position();
        self.show_chrome_menu_at_pointer(entries, position, window, cx);
    }

    /// The menu opens as at the pointer, but at `position`, where the pointer was when the user asked for the menu.
    pub(super) fn show_chrome_menu_at_pointer(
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
        let shown = self.active_tab == Some(tab) || self.extension_popup_tab() == Some(tab);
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

        let entries = dropdown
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
    fn show_page_popup(
        &mut self,
        kind: PagePopupKind,
        entries: Vec<Entry>,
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
        let kept_entries = Rc::new(entries.clone());
        let (anchor, min_width) = match placement {
            Placement::Pointer => (Anchor::TopLeft, None),
            Placement::Anchored { anchor, min_width } => (anchor, min_width),
        };
        let native = (placement == Placement::Pointer && !cx.is_test())
            .then(|| self.show_native_menu(id, &entries, position, window, cx))
            .flatten();
        let presentation = match native {
            Some(menu) => Presentation::Native { _menu: menu },
            None => {
                let page_focus = self.page_focus.clone();
                let is_select = matches!(kind, PagePopupKind::Select { .. });
                let menu = PopupMenu::build(window, cx, move |mut menu, window, cx| {
                    menu = menu.action_context(page_focus);
                    if let Some(min_width) = min_width {
                        menu = menu.min_w(min_width);
                    }
                    let menu = build_menu(menu, entries, window, cx);
                    // A picker opens with its chosen option highlighted. A context menu opens with nothing highlighted.
                    if is_select {
                        menu.select_checked_item()
                    } else {
                        menu
                    }
                });
                let dismissed =
                    cx.subscribe_in(&menu, window, move |this, _, _: &DismissEvent, _, cx| {
                        if this.page_popup.as_ref().is_some_and(|popup| popup.id == id) {
                            this.close_page_popup(cx);
                        }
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
            typed: String::new(),
            typed_at: None,
            entries: kept_entries,
        });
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
    ) -> Option<NativeMenu> {
        let mut handlers = Vec::new();
        let items = native_items(entries, &mut handlers)?;
        let (menu, chosen) = NativeMenu::show(window, &items, position, self.theme.is_dark)?;
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await.ok().flatten();
            let is_open = this
                .update_in(cx, |this, window, cx| {
                    this.release_buttons_taken_by_menu(window);
                    // The menu can close because the window closed it, for example for another menu.
                    if this.page_popup.as_ref().is_none_or(|popup| popup.id != id) {
                        return false;
                    }
                    this.page_popup = None;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            let handler = chosen.and_then(|index| handlers.get(index).cloned());
            if let (true, Some(handler)) = (is_open, handler) {
                cx.update(|window, cx| handler(window, cx)).ok();
            }
        })
        .detach();
        Some(menu)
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

    /// If the menu shows the options of a page, the page gets an answer with no pick.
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

    pub(super) fn handle_popup_typeahead(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(popup) = &mut self.page_popup else {
            return;
        };
        if !matches!(popup.kind, PagePopupKind::Select { .. }) {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.function {
            return;
        }
        let Some(text) = keystroke
            .key_char
            .as_deref()
            .filter(|text| !text.is_empty() && text.chars().all(|c| !c.is_control()))
        else {
            return;
        };
        // A space after other typed text is part of the text. A space on its own picks the option, as in a native
        // picker.
        if text == " " && popup.typed.is_empty() {
            return;
        }

        let now = Instant::now();
        if popup
            .typed_at
            .is_none_or(|typed_at| now.duration_since(typed_at) > TYPEAHEAD_TIMEOUT)
        {
            popup.typed.clear();
        }
        popup.typed_at = Some(now);
        popup.typed.push_str(text);

        // When the user types the same letter again, the selection moves to the next option that starts with it.
        let mut chars = popup.typed.chars();
        let first = chars.next();
        let repeats_one_letter = first.is_some() && chars.all(|c| Some(c) == first);
        let (prefix, after_selected) = if repeats_one_letter && popup.typed.chars().count() > 1 {
            (first.map(String::from).unwrap_or_default(), true)
        } else {
            (popup.typed.clone(), false)
        };
        if let Presentation::Drawn { menu, .. } = &popup.presentation {
            menu.update(cx, |menu, cx| {
                menu.select_item_starting_with(&prefix, after_selected, cx);
            });
        }
        cx.stop_propagation();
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
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads")))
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
        let Presentation::Drawn { menu, .. } = &popup.presentation else {
            return None;
        };
        Some(
            deferred(
                anchored()
                    .anchor(popup.anchor)
                    .position(popup.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "page-popup".into())
                            .child(menu.clone()),
                    ),
            )
            .with_priority(2)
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
                        .cursor_pointer()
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
            Entry::Submenu(label, entries) => {
                menu = menu.submenu(label, window, cx, move |menu, window, cx| {
                    build_menu(menu, entries.clone(), window, cx)
                });
            }
            Entry::Item {
                label,
                enabled,
                checked,
                shortcut,
                on_click,
            } => {
                let mut item = PopupMenuItem::new(label)
                    .disabled(!enabled)
                    .checked(checked)
                    .on_click(move |_, window, cx| on_click(window, cx));
                if let Some(action) = shortcut {
                    item = item.action(action);
                }
                menu = menu.item(item);
            }
        }
    }
    menu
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
            Entry::Submenu(label, entries) => MenuItem::Submenu {
                title: label.clone(),
                items: native_items(entries, handlers)?,
            },
            // Mac menus that open at the pointer show no shortcuts, as in Ladybird's Mac frontend and Safari.
            Entry::Item {
                label,
                enabled,
                checked,
                shortcut: _,
                on_click,
            } => {
                handlers.push(on_click.clone());
                MenuItem::Action {
                    title: label.clone(),
                    enabled: *enabled,
                    checked: *checked,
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

/// The items follow the context menus of Ladybird's other frontends.
fn context_menu_entries(
    menu: &ContextMenu,
    can_go_back: bool,
    can_go_forward: bool,
    engine: &Engine,
    tab: TabId,
) -> Vec<Entry> {
    let act = |action: ContextMenuAction| -> Handler {
        let engine = engine.clone();
        Rc::new(move |_, _| engine.context_menu_action(tab, action))
    };
    let edit = |command: EditCommand| -> Handler {
        let engine = engine.clone();
        Rc::new(move |_, _| engine.edit(tab, command))
    };
    let run = |f: fn(&Engine, TabId)| -> Handler {
        let engine = engine.clone();
        Rc::new(move |_, _| f(&engine, tab))
    };

    let mut entries = Vec::new();
    let link_entries = |entries: &mut Vec<Entry>| {
        let Some(link) = &menu.link else {
            return;
        };
        entries.push(Entry::item(
            "Open Link in New Tab",
            act(ContextMenuAction::OpenLinkInNewTab),
        ));
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            format!("Copy {}", link.noun),
            act(ContextMenuAction::CopyLink),
        ));
        entries.push(Entry::item(
            "Download Linked File",
            act(ContextMenuAction::DownloadLink),
        ));
        entries.push(Entry::item(
            "Save Link As…",
            act(ContextMenuAction::SaveLinkAs),
        ));
    };
    let has_selection = menu.selected_text.is_some();
    let text_edit_entries = |entries: &mut Vec<Entry>| {
        if menu.is_editable {
            entries.push(Entry::item("Cut", edit(EditCommand::Cut)));
        }
        if menu.is_editable || has_selection {
            entries.push(Entry::item("Copy", edit(EditCommand::Copy)));
        }
        if menu.is_editable {
            entries.push(Entry::item("Paste", edit(EditCommand::Paste)));
            entries.push(Entry::item("Select All", edit(EditCommand::SelectAll)));
        }
    };
    let highlight_entry = |entries: &mut Vec<Entry>| {
        if menu.makes_link_to_highlight {
            entries.push(Entry::item(
                "Copy Link to Highlight",
                act(ContextMenuAction::CopyLinkToHighlight),
            ));
        }
    };
    let search_entry = |entries: &mut Vec<Entry>| {
        if let Some(label) = &menu.search_label {
            entries.push(Entry::item(
                label.clone(),
                act(ContextMenuAction::SearchSelection),
            ));
        }
        highlight_entry(entries);
    };

    match menu.kind {
        ContextMenuKind::Page if menu.selected_url.is_some() => {
            entries.push(Entry::item(
                "Open Link in New Tab",
                act(ContextMenuAction::OpenSelectedUrlInNewTab),
            ));
            entries.push(Entry::Separator);
            text_edit_entries(&mut entries);
            entries.push(Entry::Separator);
            search_entry(&mut entries);
        }
        ContextMenuKind::Page => {
            if menu.misspelled_word.is_some() {
                for (index, guess) in menu.spelling_guesses.iter().enumerate() {
                    entries.push(Entry::item(
                        guess.clone(),
                        act(ContextMenuAction::ReplaceMisspelling(index as u32)),
                    ));
                }
                if menu.spelling_guesses.is_empty() {
                    entries
                        .push(Entry::item("No Guesses Found", Rc::new(|_, _| {})).enabled(false));
                }
                entries.push(Entry::Separator);
                entries.push(Entry::item(
                    "Ignore Spelling",
                    act(ContextMenuAction::IgnoreSpelling),
                ));
                entries.push(Entry::item(
                    "Learn Spelling",
                    act(ContextMenuAction::LearnSpelling),
                ));
                entries.push(Entry::Separator);
            }
            // When the menu is about editable or selected text, it leaves out the items for the page.
            if !menu.is_editable && !has_selection {
                entries.push(Entry::item("Back", run(Engine::go_back)).enabled(can_go_back));
                entries
                    .push(Entry::item("Forward", run(Engine::go_forward)).enabled(can_go_forward));
                entries.push(Entry::item("Reload", run(Engine::reload)));
                entries.push(Entry::Separator);
                entries.push(
                    Entry::item("View Page Source", run(Engine::view_source))
                        .shortcut(super::ViewSource),
                );
                entries.push(Entry::Separator);
            }
            text_edit_entries(&mut entries);
            entries.push(Entry::Separator);
            search_entry(&mut entries);
        }
        ContextMenuKind::Link => {
            link_entries(&mut entries);
            highlight_entry(&mut entries);
        }
        ContextMenuKind::Image => {
            if menu.link.is_some() {
                link_entries(&mut entries);
                entries.push(Entry::Separator);
            }
            entries.push(Entry::item(
                "Open Image in New Tab",
                act(ContextMenuAction::OpenSourceInNewTab),
            ));
            entries.push(Entry::item(
                "Open Image",
                act(ContextMenuAction::OpenSource),
            ));
            entries.push(Entry::Separator);
            entries.push(
                Entry::item("Copy Image", act(ContextMenuAction::CopyImage))
                    .enabled(menu.image_can_be_copied),
            );
            entries.push(Entry::item(
                "Copy Image Address",
                act(ContextMenuAction::CopySourceUrl),
            ));
            entries.push(Entry::item(
                "Save Image As…",
                act(ContextMenuAction::SaveSourceAs),
            ));
        }
        ContextMenuKind::Media => {
            let media = menu.media.unwrap_or_default();
            let media_toggle = |action: MediaToggle| act(ContextMenuAction::Media(action));
            entries.push(Entry::item(
                if media.is_playing { "Pause" } else { "Play" },
                media_toggle(MediaToggle::Play),
            ));
            entries.push(Entry::item(
                if media.is_muted { "Unmute" } else { "Mute" },
                media_toggle(MediaToggle::Mute),
            ));
            entries.push(Entry::item(
                if media.has_controls {
                    "Hide Controls"
                } else {
                    "Show Controls"
                },
                media_toggle(MediaToggle::Controls),
            ));
            entries.push(
                Entry::item("Loop", media_toggle(MediaToggle::Loop)).checked(media.is_looping),
            );
            if let Some(rate) = media.playback_rate {
                let speeds = PLAYBACK_RATES
                    .iter()
                    .map(|&hundredths| {
                        let label = if hundredths == 100 {
                            "Normal".to_string()
                        } else {
                            format!("{}×", f64::from(hundredths) / 100.)
                        };
                        Entry::item(label, act(ContextMenuAction::SetPlaybackRate(hundredths)))
                            .checked((rate * 100.).round() as u32 == hundredths)
                    })
                    .collect();
                entries.push(Entry::Submenu("Speed".into(), speeds));
            }
            entries.push(Entry::Separator);
            if media.is_picture_in_picture {
                entries.push(Entry::item(
                    "Exit Picture in Picture",
                    media_toggle(MediaToggle::PictureInPicture),
                ));
            } else if media.can_enter_picture_in_picture {
                entries.push(Entry::item(
                    "Picture in Picture",
                    media_toggle(MediaToggle::PictureInPicture),
                ));
            }
            if media.is_video {
                entries.push(Entry::item(
                    if media.is_fullscreen {
                        "Exit Full Screen"
                    } else {
                        "Full Screen"
                    },
                    media_toggle(MediaToggle::Fullscreen),
                ));
            }
            if menu.source_url.is_some() {
                let noun = if media.is_video { "Video" } else { "Audio" };
                entries.push(Entry::Separator);
                entries.push(Entry::item(
                    format!("Open {noun} in New Tab"),
                    act(ContextMenuAction::OpenSourceInNewTab),
                ));
                entries.push(Entry::item(
                    format!("Open {noun}"),
                    act(ContextMenuAction::OpenSource),
                ));
                entries.push(Entry::item(
                    format!("Copy {noun} Address"),
                    act(ContextMenuAction::CopySourceUrl),
                ));
                entries.push(Entry::item(
                    format!("Save {noun} As…"),
                    act(ContextMenuAction::SaveSourceAs),
                ));
            }
        }
    }
    if menu.can_inspect_element {
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            "Inspect Element",
            act(ContextMenuAction::InspectElement),
        ));
    }
    extension_entries(&mut entries, &menu.extension_items, engine, tab);
    entries
}

/// An extension with one top-level item shows it in the menu itself, and one with more shows them in a submenu of its
/// name, as in Ladybird.
fn extension_entries(
    entries: &mut Vec<Entry>,
    items: &[ExtensionMenuItem],
    engine: &Engine,
    tab: TabId,
) {
    let mut start = 0;
    while start < items.len() {
        let extension = &items[start].extension_id;
        let end = items[start..]
            .iter()
            .position(|item| &item.extension_id != extension)
            .map_or(items.len(), |offset| start + offset);
        let extension_items = &items[start..end];
        let children = extension_item_entries(extension_items, None, engine, tab);
        entries.push(Entry::Separator);
        if extension_items
            .iter()
            .filter(|item| item.parent.is_none())
            .count()
            > 1
        {
            entries.push(Entry::Submenu(
                items[start].extension_name.clone().into(),
                children,
            ));
        } else {
            entries.extend(children);
        }
        start = end;
    }
}

fn extension_item_entries(
    items: &[ExtensionMenuItem],
    parent: Option<u64>,
    engine: &Engine,
    tab: TabId,
) -> Vec<Entry> {
    items
        .iter()
        .filter(|item| item.parent == parent)
        .map(|item| {
            if item.kind == ExtensionMenuItemKind::Separator {
                return Entry::Separator;
            }
            if items.iter().any(|other| other.parent == Some(item.id)) {
                return Entry::Submenu(
                    item.title.clone().into(),
                    extension_item_entries(items, Some(item.id), engine, tab),
                );
            }
            let engine = engine.clone();
            let id = item.id;
            Entry::item(
                item.title.clone(),
                Rc::new(move |window, _| {
                    let modifiers = crate::page::modifier_bits(&window.modifiers());
                    engine.click_extension_menu_item(tab, id, modifiers);
                }),
            )
            .enabled(item.enabled)
            .checked(item.checked)
        })
        .collect()
}
