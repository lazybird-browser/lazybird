use std::rc::Rc;

use gpui::{Window, prelude::*};

use super::{
    Browser,
    page_popups::{Entry, Handler, PagePopupKind, Placement},
};
use crate::engine::{
    ContextMenu, ContextMenuAction, ContextMenuKind, EditCommand, Engine, ExtensionMenuItem,
    ExtensionMenuItemKind, MediaToggle, TabId,
};

/// The speeds of media that the context menu offers, in hundredths of the normal speed, as in Firefox.
const PLAYBACK_RATES: [u32; 5] = [50, 100, 125, 150, 200];

/// Ladybird cuts the text of its search item to as many characters.
const LONGEST_TEXT_IN_LABEL: usize = 32;

impl Browser {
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
        let in_extension_page = self.extension_popup_tab() == Some(tab)
            || self.shown_extension_sidebar_tab() == Some(tab);
        if self.active_tab != Some(tab) && !in_extension_page {
            return;
        }
        let (x, y) = context_menu.position;
        let Some(position) = self.page_to_window(tab, x, y) else {
            return;
        };
        let (can_go_back, can_go_forward) = self
            .active_tab()
            .filter(|_| !in_extension_page)
            .map_or((false, false), |tab| (tab.can_go_back, tab.can_go_forward));

        let entries = context_menu_entries(
            &context_menu,
            can_go_back,
            can_go_forward,
            self.privacy.is_private(),
            &engine,
            tab,
        );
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
}

/// The items follow the context menus of Ladybird's other frontends.
pub(super) fn context_menu_entries(
    menu: &ContextMenu,
    can_go_back: bool,
    can_go_forward: bool,
    in_private_window: bool,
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
        if !in_private_window {
            entries.push(Entry::item(
                "Open Link in New Window",
                act(ContextMenuAction::OpenLinkInNewWindow),
            ));
        }
        entries.push(Entry::item(
            "Open Link in Private Window",
            act(ContextMenuAction::OpenLinkInPrivateWindow),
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
    let look_up_entry = |entries: &mut Vec<Entry>| {
        if let Some(text) = &menu.look_up_text {
            entries.push(Entry::item(
                format!("Look Up “{}”", shortened(text)),
                act(ContextMenuAction::LookUp),
            ));
            entries.push(Entry::Separator);
        }
    };
    let search_entry = |entries: &mut Vec<Entry>| {
        if let Some(label) = &menu.search_label {
            entries.push(Entry::item(
                label.clone(),
                act(ContextMenuAction::SearchSelection),
            ));
        }
        if menu.makes_link_to_highlight {
            entries.push(Entry::item(
                "Copy Link to Highlight",
                act(ContextMenuAction::CopyLinkToHighlight),
            ));
        }
    };

    match menu.kind {
        ContextMenuKind::Page if menu.selected_url.is_some() => {
            look_up_entry(&mut entries);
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
            look_up_entry(&mut entries);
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
            entries.push(Entry::Separator);
            text_edit_entries(&mut entries);
            entries.push(Entry::Separator);
            search_entry(&mut entries);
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

fn shortened(text: &str) -> String {
    match text.char_indices().nth(LONGEST_TEXT_IN_LABEL) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// An extension with one top-level item shows it in the menu itself, and one with more shows them in a submenu of its
/// name, as in Ladybird.
pub(super) fn extension_entries(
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

pub(super) fn extension_item_entries(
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
