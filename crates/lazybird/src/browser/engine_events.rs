use gpui::{Window, prelude::*};

use super::{
    Browser, EngineState, PICTURE_IN_PICTURE_BUTTON, Privacy, Tab, render_image, window_is_dark,
};
use crate::engine::EngineEvent;

/// What the debug log says of the event. People attach these logs to bug reports, so the log has only the name of an event
/// of a private window, which can hold URLs, titles and what the user typed.
fn log_line(event: &EngineEvent, privacy: Privacy) -> Option<String> {
    match event {
        // Frames come too often, and script results can be long.
        EngineEvent::FrameReady(_) | EngineEvent::ScriptResult { .. } => None,
        // The focused window gets these, also when they come from a private window behind it.
        EngineEvent::ChooseSavePath { .. }
        | EngineEvent::DownloadFinished { .. }
        | EngineEvent::OpenDownloadedFile { .. } => Some(event.name()),
        _ if privacy.is_private() => Some(event.name()),
        // The tree has the whole text of the page: tens of megabytes for a long one.
        EngineEvent::AccessibilityTree(tab, update) => Some(format!(
            "AccessibilityTree({tab}, {} nodes, {} removed)",
            update.nodes.len(),
            update.removed.len()
        )),
        _ => Some(format!("{event:?}")),
    }
}

impl Browser {
    pub fn handle_engine_event(
        &mut self,
        event: EngineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if log::log_enabled!(log::Level::Debug)
            && let Some(line) = log_line(&event, self.privacy)
        {
            log::debug!("{line}");
        }
        match event {
            EngineEvent::Ready(Ok(())) => {
                self.engine_state = EngineState::Running;
                if let Some(engine) = &self.engine {
                    // The engine drops the commands that come before it runs. So tell it about the window again.
                    engine.open_window(self.window_id, self.privacy.is_private());
                    engine.set_system_appearance(window_is_dark(window));
                    engine.send_downloads();
                }
                // The engine drops the display that it got before it ran.
                self.display = None;
                self.send_display(window, cx);
                self.open_pending_contents(window, cx);
            }
            EngineEvent::Ready(Err(error)) => {
                self.engine_state = EngineState::Failed(error.into());
            }
            EngineEvent::Stopped(exit_code) => {
                log::info!("The engine stopped with exit code {exit_code}");
                // An engine that ran stops when the app quits. It also stops when the process gets a request to end,
                // for example SIGTERM, because the engine handles that signal. In both cases, the browser has nothing
                // to show without the engine. So the app quits.
                if matches!(self.engine_state, EngineState::Running) {
                    cx.quit();
                }
                if !matches!(self.engine_state, EngineState::Failed(_)) {
                    self.engine_state = EngineState::Stopped;
                }
                self.tabs.clear();
                self.hidden_splits.clear();
                self.extension_sidebars.sidebars.clear();
                self.active_tab = None;
                self.groups.clear();
                self.group_editor = None;
                if let Some(page_view) = &self.page_view {
                    page_view.set_tab(None);
                    page_view.set_remote_layer(None);
                }
                self.remote_layer = None;
            }
            EngineEvent::TabOpened {
                tab,
                opener,
                activate,
                ..
            } => {
                let index = opener
                    .and_then(|opener| self.tab_index(opener))
                    .map_or(self.tabs.len(), |index| index + 1)
                    .max(self.pinned_count());
                let mut new_tab = Tab::new(tab);
                new_tab.history_key = self.give_history_key(tab, None);
                new_tab.group = opener
                    .and_then(|opener| self.tabs.iter().find(|tab| tab.id == opener))
                    .and_then(|opener| opener.group);
                self.tabs.insert(index, new_tab);
                if activate || self.active_tab.is_none() {
                    self.activate_tab(tab, window, cx);
                }
            }
            EngineEvent::TabClosed(tab) => self.remove_tab(tab, window, cx),
            EngineEvent::CloseAnswered { tab, may_close } => {
                self.close_answered(tab, may_close, window, cx)
            }
            EngineEvent::TabDiscarded(tab) => self.tab_discarded(tab, window, cx),
            EngineEvent::ShowTab(tab) => self.show_tab(tab, window, cx),
            EngineEvent::ActivateTab(tab) => {
                if self.active_tab != Some(tab) && self.has_tab(tab) {
                    self.activate_tab(tab, window, cx);
                }
            }
            EngineEvent::TabSuccessor { tab, successor } => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.successor = successor;
                }
            }
            EngineEvent::BookmarksPage(page, message) => {
                self.bookmarks_page_message(page, message, window, cx)
            }
            EngineEvent::OpenDownloadedFile { path, reveal } => {
                if reveal {
                    cx.reveal_path(&path);
                } else {
                    cx.open_with_system(&path);
                }
            }
            EngineEvent::TitleChanged(tab, title) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.title = title.into();
                }
                // The title is the first news from the new page itself: the engine reports a new URL while the old page
                // is still there. Waiting for the page to load would show its Firefox banner until then.
                self.adapt_firefox_add_ons_site(tab);
            }
            EngineEvent::UrlChanged { tab, url, address } => {
                // A new URL replaces the page. So a screenshot's still image of the old page shows nothing that is
                // there now.
                if self
                    .tabs
                    .iter()
                    .any(|candidate| candidate.id == tab && *candidate.url != *url)
                {
                    self.close_screenshot_of(tab, window, cx);
                }
                let is_active = self.active_tab == Some(tab);
                let was_new_tab_page = self
                    .tabs
                    .iter()
                    .find(|candidate| candidate.id == tab)
                    .is_some_and(|tab| super::new_tab_page::is_new_tab_page(&tab.url));
                if self.tabs.iter().any(|candidate| {
                    candidate.id == tab && !super::reader_view::same_page(&candidate.url, &url)
                }) {
                    self.reset_reader_view(tab, cx);
                }
                if let Some(tab) = self.tab_mut(tab) {
                    tab.url = url.clone().into();
                    tab.address = address;
                }
                if is_active {
                    self.show_active_tab_address(window, cx);
                    if super::new_tab_page::is_new_tab_page(&url) && !was_new_tab_page {
                        self.new_tab_page_shown(window, cx);
                    }
                }
            }
            EngineEvent::LoadingChanged(tab, is_loading) => {
                let Some(tab_state) = self.tab_mut(tab) else {
                    return;
                };
                tab_state.is_loading = is_loading;
                if is_loading {
                    self.reset_reader_view(tab, cx);
                } else {
                    // When a page finishes loading, the find matches can change.
                    self.refresh_find(tab, cx);
                    if let Some(engine) = &self.engine {
                        engine.run_script(tab, PICTURE_IN_PICTURE_BUTTON);
                    }
                    self.adapt_firefox_add_ons_site(tab);
                    self.check_reader_view(tab, cx);
                }
            }
            EngineEvent::NavigationChanged {
                tab,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                }
            }
            EngineEvent::FrameReady(tab) => {
                let Some(frame) = self
                    .engine
                    .as_ref()
                    .and_then(|engine| engine.take_frame(tab))
                else {
                    return;
                };
                if self.shows_remote_layer() {
                    return;
                }
                // Only the tabs that show keep their frames. When a tab shows again, the engine sends its frame again.
                let shows = self.active_tab == Some(tab)
                    || self.is_split(tab)
                    || self.extension_popup_tab() == Some(tab)
                    || self.shown_extension_sidebar_tab() == Some(tab);
                if !shows {
                    return;
                }
                let scale_factor = frame.device_pixel_ratio;
                log::debug!(
                    "Frame of tab {tab}: {}x{} at {scale_factor}x",
                    frame.width,
                    frame.height
                );
                let Some(image) = render_image(frame) else {
                    return;
                };
                crate::frame_times::accepted_by_window(tab);
                let previous = if self.extension_popup_tab() == Some(tab) {
                    self.extension_buttons
                        .popup_frame
                        .replace((image, scale_factor))
                } else if let Some(sidebar) = self.extension_sidebar_mut(tab) {
                    sidebar.frame.replace((image, scale_factor))
                } else {
                    self.tab_mut(tab)
                        .and_then(|tab| tab.frame.replace((image, scale_factor)))
                };
                // Each frame is a separate texture. So drop the old texture when the next frame replaces it.
                if let Some((previous, _)) = previous {
                    cx.drop_image(previous, Some(window));
                }
            }
            EngineEvent::FaviconChanged(tab, favicon) => {
                let favicon = favicon
                    .map(|favicon| {
                        crate::favicon::shrink_favicon(favicon, crate::favicon::SMALL_FAVICON)
                    })
                    .and_then(render_image);
                let previous = self
                    .tab_mut(tab)
                    .and_then(|tab| std::mem::replace(&mut tab.favicon, favicon));
                if let Some(previous) = previous {
                    cx.drop_image(previous, Some(window));
                }
            }
            EngineEvent::CursorChanged(tab, cursor) => {
                if self.main_pane_tab() == Some(tab)
                    && let Some(page_view) = &self.page_view
                {
                    page_view.set_cursor(&cursor);
                }
                self.split_tab_cursor_changed(tab, &cursor);
                self.extension_popup_cursor_changed(tab, &cursor);
                self.extension_sidebar_cursor_changed(tab, &cursor);
                if let Some(tab) = self.tab_mut(tab) {
                    tab.cursor = cursor;
                }
            }
            EngineEvent::PageBackgroundChanged(tab, color) => {
                if self.extension_popup_tab() == Some(tab) {
                    self.extension_buttons.popup_background = Some(color);
                } else if let Some(sidebar) = self.extension_sidebar_mut(tab) {
                    sidebar.background = Some(color);
                } else if let Some(tab) = self.tab_mut(tab) {
                    tab.page_background = Some(color);
                }
            }
            EngineEvent::PageCrashChanged(tab, crash) => {
                self.page_crash_changed(tab, crash, window, cx)
            }
            EngineEvent::RemoteLayerChanged(_, context_id) => {
                match &self.page_view {
                    Some(page_view) => {
                        page_view.set_remote_layer(context_id);
                        self.remote_layer = context_id;
                    }
                    None => self.remote_layer = None,
                }
                log::info!(
                    "The page area shows {}",
                    match self.remote_layer {
                        Some(context_id) => format!("the Compositor's remote layer ({context_id})"),
                        None => "copies of the frames".into(),
                    }
                );
                // When the remote layer goes away, the engine sends the frames again. So the copies are not necessary.
                if self.shows_remote_layer() {
                    self.drop_frames(window, cx);
                }
            }
            EngineEvent::SplitLayerChanged(_, layer) => self.split_layer_changed(layer),
            EngineEvent::ExtensionSidebarLayerChanged(_, layer) => {
                self.extension_sidebar_layer_changed(layer)
            }
            EngineEvent::ExtensionSidebarOpened {
                tab,
                extension_id,
                name,
                ..
            } => self.extension_sidebar_opened(tab, extension_id, name, window, cx),
            EngineEvent::ExtensionSidebarVisibility { tab, visible } => {
                self.extension_sidebar_visibility_changed(tab, visible, window, cx)
            }
            EngineEvent::ExtensionSidebarClosed(tab) => {
                self.extension_sidebar_closed(tab, window, cx)
            }
            EngineEvent::ExtensionSidebars { sidebars, .. } => {
                self.extension_sidebars_changed(sidebars, cx)
            }
            EngineEvent::ExtensionColors { colors, .. } => {
                self.extension_colors_changed(colors, cx)
            }
            EngineEvent::ExtensionActions {
                actions,
                has_extensions,
                ..
            } => self.extension_actions_changed(actions, has_extensions, window, cx),
            EngineEvent::ExtensionPopup(change) => self.extension_popup_changed(change, window, cx),
            EngineEvent::ExtensionPopupLayerChanged(_, layer) => {
                self.extension_popup_layer_changed(layer)
            }
            EngineEvent::TabPreview(tab, preview) => {
                let preview = preview.and_then(render_image);
                self.set_tab_preview(tab, preview, window, cx)
            }
            EngineEvent::LinkHovered(tab, url) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.hovered_link = url.map(Into::into);
                }
            }
            EngineEvent::ContextMenu(tab, menu) => self.show_context_menu(tab, menu, window, cx),
            EngineEvent::ExtensionMenuIcons { tab, menu, icons } => {
                self.extension_menu_icons_changed(tab, menu, &icons, cx)
            }
            EngineEvent::ExtensionMenuChanged {
                tab,
                menu,
                extension_id,
                items,
            } => self.extension_menu_changed(tab, menu, &extension_id, items, window, cx),
            EngineEvent::SelectDropdown(tab, dropdown) => {
                self.show_select_dropdown(tab, dropdown, window, cx)
            }
            EngineEvent::SelectDropdownClosed(tab) => self.page_closed_select_dropdown(tab, cx),
            EngineEvent::ChooseSavePath {
                request,
                suggested_path,
            } => self.choose_save_path(request, suggested_path, window, cx),
            EngineEvent::DownloadFinished { name, path } => {
                let message = if name.is_empty() {
                    "Download finished".to_string()
                } else {
                    format!("Downloaded {name}")
                };
                self.show_notice(message, Some(path), window, cx);
            }
            EngineEvent::Error(message) => {
                log::error!("{message}");
                self.show_notice(message, None, window, cx);
            }
            EngineEvent::Dialog(tab, dialog) => {
                self.show_dialog(tab, dialog, window, cx);
                self.show_window_that_asks(tab, window, cx);
            }
            EngineEvent::FilePicker {
                tab,
                allow_multiple,
                accept,
            } => self.show_file_picker(tab, allow_multiple, accept, window, cx),
            EngineEvent::DatePicker(tab, request) => {
                self.show_date_picker(tab, request, window, cx)
            }
            EngineEvent::QuestionWithdrawn(tab, question) => {
                self.withdraw_page_question(tab, question, window, cx)
            }
            EngineEvent::ColorPicker(tab, picker, color) => {
                self.show_color_picker(tab, picker, color, window, cx)
            }
            EngineEvent::TopSites(pages) => self.set_most_visited_sites(pages, cx),
            EngineEvent::SiteDetails { address, page } => {
                self.site_details_arrived(&address, page, window, cx)
            }
            EngineEvent::SessionHistory { tab, back, entries } => {
                self.session_history_arrived(tab, back, entries, window, cx)
            }
            EngineEvent::ChooseExtensionFile => self.choose_extension_file(window, cx),
            EngineEvent::ExtensionPrompt(prompt) => self.show_extension_prompt(prompt, window, cx),
            EngineEvent::ExtensionPermissionPromptWithdrawn(request) => {
                self.extension_permission_prompt_withdrawn(request, window, cx)
            }
            EngineEvent::Notice { title, text } => {
                let message = if title.is_empty() {
                    text
                } else {
                    format!("{title}: {text}")
                };
                self.show_notice(message, None, window, cx);
            }
            EngineEvent::InputMethodState(tab, state) => {
                self.input_method_state_changed(tab, state)
            }
            EngineEvent::ZoomChanged(tab, zoom) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.zoom = zoom;
                }
            }
            EngineEvent::PasskeyPrompt(tab, prompt) => {
                self.show_passkey_prompt(tab, prompt, window, cx)
            }
            EngineEvent::PasskeyPhoneState(tab, state) => {
                self.passkey_phone_state_changed(tab, state, cx)
            }
            EngineEvent::Screenshot {
                tab,
                request,
                image,
            } => self.screenshot_taken(tab, request, image, window, cx),
            EngineEvent::SiteSettings(tab, settings) => {
                self.site_settings_changed(tab, settings, cx)
            }
            EngineEvent::PasskeyPromptDismissed(tab) => {
                self.dismiss_passkey_prompt(tab, window, cx)
            }
            EngineEvent::DevToolsChanged(port) => {
                self.update_menus(cx);
                if let Some(port) = port {
                    self.show_notice(
                        format!("The developer tools listen on localhost:{port}"),
                        None,
                        window,
                        cx,
                    );
                }
            }
            EngineEvent::TabIndicators {
                tab,
                indicators,
                muted,
            } => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.indicators = indicators;
                    tab.muted = muted;
                    tab.engine_muted = muted;
                }
            }
            EngineEvent::DisplaySharing { tab, displays } => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.shared_displays = displays;
                }
            }
            EngineEvent::ExternalUrlConfirmation(tab, request) => {
                self.show_external_url_confirmation(tab, request, window, cx)
            }
            EngineEvent::Authentication(tab, request) => {
                self.show_authentication(tab, request, window, cx)
            }
            EngineEvent::AuthenticationCancelled { tab, request } => {
                self.cancel_authentication(tab, request, window, cx)
            }
            EngineEvent::PasteConfirmation {
                tab,
                request,
                position,
            } => self.show_paste_prompt(tab, request, position, window, cx),
            EngineEvent::PasteConfirmationCancelled { tab, request } => {
                self.cancel_paste_prompt(tab, request)
            }
            EngineEvent::ValidationMessage {
                tab,
                position,
                message,
            } => self.show_validation_message(tab, position, message, window, cx),
            EngineEvent::TooltipChanged {
                tab,
                position,
                text,
            } => self.tooltip_changed(tab, position, text, window, cx),
            EngineEvent::DictionaryLookup(tab, lookup) => {
                self.show_definition(tab, lookup, window, cx)
            }
            EngineEvent::AccessibilityTree(tab, update) => {
                if let Some(tree) = self.tab_mut(tab).and_then(|tab| tab.accessibility.as_ref()) {
                    tree.borrow_mut().update(tab, update);
                    cx.notify();
                }
            }
            EngineEvent::AccessibilityFocus { tab, node } => {
                if let Some(tree) = self.tab_mut(tab).and_then(|tab| tab.accessibility.as_ref()) {
                    tree.borrow_mut().set_focus(node);
                    cx.notify();
                }
            }
            EngineEvent::AccessibilityAnnouncement {
                tab,
                text,
                assertive,
            } => {
                if self.active_tab == Some(tab)
                    && let Some(tree) = self.tab_mut(tab).and_then(|tab| tab.accessibility.as_ref())
                {
                    tree.borrow_mut().announce(text, assertive);
                    cx.notify();
                }
            }
            EngineEvent::PointerLock { tab, locked, host } => {
                self.pointer_lock_changed(tab, locked, host, window, cx)
            }
            EngineEvent::PermissionPrompt(tab, prompt) => {
                self.show_permission_prompt(tab, prompt, cx)
            }
            EngineEvent::PermissionPromptCancelled { tab, request } => {
                self.cancel_permission_prompt(tab, request, cx)
            }
            EngineEvent::Suggestions {
                query,
                suggestions,
                is_final,
            } => self.location_bar.update(cx, |location_bar, cx| {
                location_bar.suggestions_arrived(query, &suggestions, is_final, window, cx)
            }),
            EngineEvent::ExtensionKeywords(keywords) => {
                self.location_bar.update(cx, |location_bar, cx| {
                    location_bar.set_extension_keywords(&keywords, window, cx)
                })
            }
            EngineEvent::ExtensionSuggestions {
                extension_load,
                query,
                suggestions,
                ..
            } => self.location_bar.update(cx, |location_bar, cx| {
                location_bar.extension_suggestions_arrived(
                    extension_load,
                    query,
                    &suggestions,
                    window,
                    cx,
                )
            }),
            EngineEvent::AppearanceSettings(settings) => {
                let was_shown = self.shows_bookmarks_bar(cx);
                self.appearance_settings = settings;
                if std::mem::replace(&mut self.has_appearance_settings, true) {
                    self.slide_bookmarks_bar(was_shown, cx);
                }
                self.update_theme(window, cx);
                self.update_menus(cx);
            }
            EngineEvent::TabSettings(settings) => self.tab_settings_changed(settings, cx),
            EngineEvent::WelcomeSettings(settings) => {
                self.welcome_settings_changed(settings, window, cx)
            }
            EngineEvent::SwipeAvailable { tab, gesture, back } => {
                self.swipe_available(tab, gesture, back, window, cx)
            }
            EngineEvent::FindResult {
                tab,
                current_match,
                match_count,
            } => self.find_result(tab, current_match, match_count, cx),
            EngineEvent::ScriptResult {
                tab,
                request_id,
                text,
            } => {
                if !self.reader_view_result(tab, request_id, &text, cx)
                    && !self.screenshot_element_result(tab, request_id, &text, cx)
                {
                    self.script_result(tab, request_id, text, cx);
                }
            }
            EngineEvent::DownloadChanged(download) => {
                self.downloads
                    .update(cx, |downloads, cx| downloads.update(download, cx));
            }
            EngineEvent::DownloadRemoved(id) => self
                .downloads
                .update(cx, |downloads, cx| downloads.remove(id, cx)),
            // The clipboard belongs to the app, so the hub reads and writes it. The hub also does the requests of
            // extensions for the windows, and picture-in-picture windows are windows of their own. The hub keeps the
            // new tab page, which each window reads when it opens a tab, and the bookmarks.
            EngineEvent::ReadClipboard(_)
            | EngineEvent::BookmarksChanged(_)
            | EngineEvent::BookmarkIcon { .. }
            | EngineEvent::WriteClipboard(_)
            | EngineEvent::WindowRequest(_)
            | EngineEvent::ReopenClosedSession { .. }
            | EngineEvent::ForgetClosedSession { .. }
            | EngineEvent::PictureInPicture(_)
            | EngineEvent::NewTabPage(_)
            | EngineEvent::BookmarksToSync(_)
            | EngineEvent::HistoryPages { .. }
            | EngineEvent::HistoryRemoved { .. } => {}
        }
        self.sync_location_bar(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{AccessibilityNode, AccessibilityTreeUpdate};

    #[test]
    fn the_log_has_only_the_names_of_a_private_windows_events() {
        let event = EngineEvent::TitleChanged(7, "Secret".into());
        assert_eq!(
            log_line(&event, Privacy::Private).as_deref(),
            Some("TitleChanged")
        );
        assert!(log_line(&event, Privacy::Normal).is_some_and(|line| line.contains("Secret")));
        assert_eq!(log_line(&EngineEvent::FrameReady(7), Privacy::Normal), None);
    }

    #[test]
    fn the_log_leaves_out_the_text_of_the_accessibility_tree() {
        let update = AccessibilityTreeUpdate {
            whole_tree: true,
            root: 1,
            nodes: vec![AccessibilityNode {
                name: "A long text".into(),
                ..Default::default()
            }],
            removed: vec![2],
        };
        assert_eq!(
            log_line(&EngineEvent::AccessibilityTree(7, update), Privacy::Normal).as_deref(),
            Some("AccessibilityTree(7, 1 nodes, 1 removed)")
        );
    }
}
