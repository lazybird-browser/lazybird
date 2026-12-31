//! The items that extensions add to a menu, which they can change while the menu is open.

use std::{rc::Rc, sync::Arc};

use gpui::{Context, Image, Window};

use super::{
    Browser,
    page_popups::{Entry, MenuContents},
};
use crate::engine::{Engine, ExtensionMenuItem, ExtensionMenuItemKind, ExtensionMenuOwner, TabId};

/// Dropping this tells the extensions that the menu closed.
pub(super) struct ExtensionItems {
    engine: Engine,
    tab: TabId,
    menu: u64,
    items: Vec<ExtensionMenuItem>,
    /// The menu of an extension's own button or row shows its items without a submenu of its name.
    grouped: bool,
    /// The extension that made the menu its own. Its items come before the browser's entries.
    overriding_extension: Option<String>,
}

impl ExtensionItems {
    pub(super) fn new(
        engine: Engine,
        tab: TabId,
        menu: u64,
        items: Vec<ExtensionMenuItem>,
        overriding_extension: Option<String>,
    ) -> Self {
        Self {
            engine,
            tab,
            menu,
            items,
            grouped: true,
            overriding_extension,
        }
    }

    /// The items come after the menu opened, with a change to it.
    fn open(engine: Engine, tab: TabId, owner: ExtensionMenuOwner) -> Self {
        let grouped = !matches!(
            owner,
            ExtensionMenuOwner::Button(..) | ExtensionMenuOwner::Tools(_)
        );
        let menu = engine.open_extension_menu(tab, owner);
        Self {
            engine,
            tab,
            menu,
            items: Vec::new(),
            grouped,
            overriding_extension: None,
        }
    }

    /// The entries of the menu: those of the overriding extension, those of the browser, and then those of the other
    /// extensions.
    pub(super) fn add_to(&self, browser_entries: &[Entry]) -> Vec<Entry> {
        let (first, last): (Vec<_>, Vec<_>) = self
            .items
            .iter()
            .cloned()
            .partition(|item| Some(&item.extension_id) == self.overriding_extension.as_ref());
        let mut entries = extension_item_entries(&first, None, &self.engine, self.tab);
        entries.push(Entry::Separator);
        entries.extend_from_slice(browser_entries);
        extension_entries(&mut entries, &last, self.grouped, &self.engine, self.tab);
        entries
    }

    pub(super) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The new items take the place of the extension's old ones. Returns whether this changes the menu.
    fn replace(&mut self, extension_id: &str, items: Vec<ExtensionMenuItem>) -> bool {
        let is_of_extension = |item: &ExtensionMenuItem| item.extension_id == extension_id;
        let start = self
            .items
            .iter()
            .position(is_of_extension)
            .unwrap_or(self.items.len());
        let count = self.items[start..]
            .iter()
            .take_while(|item| is_of_extension(item))
            .count();
        let old = start..start + count;
        if self.items[old.clone()] == items[..] {
            return false;
        }
        self.items.splice(old, items);
        true
    }

    fn set_icons(&mut self, icons: &[(u64, Arc<Image>)]) {
        for item in &mut self.items {
            if let Some((_, icon)) = icons.iter().find(|(id, _)| *id == item.id) {
                item.icon = Some(icon.clone());
            }
        }
    }
}

impl Drop for ExtensionItems {
    fn drop(&mut self) {
        self.engine.hide_extension_menu(self.tab, self.menu);
    }
}

impl Browser {
    /// The menu opens with the browser's entries, and the items of extensions join them. They are for `tab`, and a tab
    /// that has not loaded has none.
    pub(super) fn with_extension_items(
        &self,
        entries: Vec<Entry>,
        tab: Option<TabId>,
        owner: ExtensionMenuOwner,
    ) -> MenuContents {
        let tab = tab.filter(|tab| {
            self.tabs
                .iter()
                .any(|candidate| candidate.id == *tab && !candidate.unloaded)
        });
        let extensions = self
            .engine
            .clone()
            .zip(tab)
            .map(|(engine, tab)| ExtensionItems::open(engine, tab, owner));
        MenuContents {
            entries,
            extensions,
        }
    }

    pub(super) fn extension_menu_changed(
        &mut self,
        tab: TabId,
        menu: u64,
        extension_id: &str,
        items: Vec<ExtensionMenuItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self
            .page_popup
            .as_mut()
            .and_then(|popup| popup.extension_items_mut())
            .filter(|extensions| extensions.tab == tab && extensions.menu == menu)
            .is_some_and(|extensions| extensions.replace(extension_id, items));
        if changed {
            self.update_page_popup_entries(window, cx);
        }
    }

    pub(super) fn extension_menu_icons_changed(
        &mut self,
        tab: TabId,
        menu: u64,
        icons: &[(u64, Arc<Image>)],
        cx: &mut Context<Self>,
    ) {
        let extensions = self
            .page_popup
            .as_mut()
            .and_then(|popup| popup.extension_items_mut())
            .filter(|extensions| extensions.tab == tab && extensions.menu == menu);
        if let Some(extensions) = extensions {
            extensions.set_icons(icons);
            self.update_page_popup_images(cx);
        }
    }
}

/// An extension with one top-level item shows it in the menu itself, and one with more shows them in a submenu of its
/// name, as in Ladybird.
fn extension_entries(
    entries: &mut Vec<Entry>,
    items: &[ExtensionMenuItem],
    grouped: bool,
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
        let top_level_items = extension_items.iter().filter(|item| item.parent.is_none());
        if grouped && top_level_items.count() > 1 {
            entries.push(Entry::submenu(
                items[start].extension_name.clone(),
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
                return Entry::submenu(
                    item.title.clone(),
                    extension_item_entries(items, Some(item.id), engine, tab),
                )
                .image(item.icon.clone());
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
            .image(item.icon.clone())
        })
        .collect()
}
