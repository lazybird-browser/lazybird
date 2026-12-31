/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibCore/EventLoop.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/Cursor.h>
#include <LibGfx/SharedImageBuffer.h>
#include <LibWebCommon/HTML/FileFilter.h>
#include <LibWebCommon/HTML/SelectItem.h>
#include <LibWebCommon/HTML/SelectedFile.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/SecureContexts/AbstractOperations.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/WebView/Debugger.h>
#include <LibWebCommon/WebView/DictionaryLookup.h>
#include <LibWebView/Application.h>
#include <LibWebView/ExtensionPopup.h>
#include <LibWebView/PageBackingStores.h>
#include <LibWebView/Settings.h>
#include <LibWebView/URL.h>
#include <LibWebView/Utilities.h>

#include "Engine.h"
#include "LbString.h"
#include "View.h"

#include <math.h>

namespace Lazybird {

ErrorOr<NonnullOwnPtr<View>> View::create(Engine& engine, LbTabId tab_id, WebView::IsPrivate is_private, Web::DevicePixelSize viewport_size, double device_pixel_ratio, Optional<WebView::CanonicalTraversable&> traversable)
{
    auto view = adopt_own(*new View(engine, tab_id, is_private, viewport_size, device_pixel_ratio));
    // A tab stays hidden until the shell makes it the active tab.
    TRY(view->initialize_tab(Web::HTML::VisibilityState::Hidden, traversable));
    view->set_current_tab_of_window(false);
    // Ladybird discards only a tab whose history the UI keeps, so that the tab can come back. A private window keeps
    // none, as in Ladybird.
    if (is_private == WebView::IsPrivate::No)
        view->set_reports_session_history(true);
    // Without a remote layer, the shell paints the frames itself. So the Compositor must keep the frames in memory that
    // the CPU can read.
    view->set_presents_from_cpu_memory(!engine.shows_remote_layer());
    view->set_page_background_color_to_system_canvas(engine.theme_is_dark());
    return view;
}

ErrorOr<NonnullOwnPtr<View>> View::create_extension_popup(Engine& engine, LbTabId tab_id, WebView::ViewImplementation& owner_view)
{
    auto device_pixel_ratio = owner_view.device_pixel_ratio();
    // The page uses the minimum size of the popup until it asks for another size.
    auto size = (WebView::ExtensionPopup::minimum_size.to_type<double>() * device_pixel_ratio).to_rounded<int>().to_type<Web::DevicePixels>();
    auto view = adopt_own(*new View(engine, tab_id, owner_view.is_private(), size, device_pixel_ratio));
    view->m_is_extension_popup = true;
    view->m_shown_in_shell = false;
    view->set_owner_view(owner_view);
    TRY(view->initialize_tab(Web::HTML::VisibilityState::Visible));
    view->set_presents_from_cpu_memory(!uses_page_hosts);
    view->set_page_background_color_to_system_canvas(engine.theme_is_dark());
    return view;
}

ErrorOr<NonnullOwnPtr<View>> View::create_extension_sidebar(Engine& engine, LbTabId tab_id, WebView::ViewImplementation& tab, u64 window_id)
{
    auto device_pixel_ratio = tab.device_pixel_ratio();
    // The shell gives the sidebar its size as soon as it shows the sidebar.
    auto size = tab.viewport_size();
    size.set_width(Web::DevicePixels { static_cast<int>(320 * device_pixel_ratio) });
    auto view = adopt_own(*new View(engine, tab_id, tab.is_private(), size, device_pixel_ratio));
    view->m_extension_sidebar_window = window_id;
    TRY(view->initialize_tab(Web::HTML::VisibilityState::Visible));
    view->set_presents_from_cpu_memory(!engine.shows_remote_layer());
    view->set_page_background_color_to_system_canvas(engine.theme_is_dark());
    return view;
}

ErrorOr<NonnullOwnPtr<View>> View::create_picture_in_picture(Engine& engine, LbTabId tab_id, WebView::ViewImplementation& owner_view, WebView::CanonicalTraversable& traversable, Web::DevicePixelSize size, double device_pixel_ratio)
{
    auto view = adopt_own(*new View(engine, tab_id, owner_view.is_private(), size, device_pixel_ratio));
    view->m_is_picture_in_picture = true;
    view->set_owner_view(owner_view);
    TRY(view->initialize_tab(Web::HTML::VisibilityState::Visible, traversable));
    view->set_presents_from_cpu_memory(!engine.shows_remote_layer());
    view->set_page_background_color_to_system_canvas(engine.theme_is_dark());
    return view;
}

void View::apply_theme(Core::AnonymousBuffer const& theme, bool dark)
{
    update_system_theme(theme);
    set_page_background_color_to_system_canvas(dark);
    update_interface_color_scheme();
}

static u32 color_of(Gfx::Color color)
{
    return (static_cast<u32>(color.red()) << 24) | (static_cast<u32>(color.green()) << 16) | (static_cast<u32>(color.blue()) << 8) | color.alpha();
}

View::View(Engine& engine, LbTabId tab_id, WebView::IsPrivate private_session, Web::DevicePixelSize initial_viewport_size, double device_pixel_ratio)
    : HeadlessWebView(engine.theme(), initial_viewport_size, private_session)
    , m_engine(engine)
    , m_tab_id(tab_id)
{
    m_device_pixel_ratio = device_pixel_ratio;

    auto const& callbacks = m_engine.callbacks();

    install_navigation_hooks();
    install_pointer_hooks();
    install_window_hooks();
    install_picker_hooks();
    install_prompt_hooks();
    install_dialog_hooks();
    install_passkey_hooks();
    install_accessibility_hooks();

    on_find_in_page = [this, &callbacks](size_t current_match_index, Optional<size_t> const& total_match_count) {
        auto count = total_match_count.has_value() ? static_cast<i64>(*total_match_count) : -1;
        callbacks.find_result(callbacks.context, m_tab_id, current_match_index, count);
    };

    on_screen_wake_lock_state_changed = [this](Web::ScreenWakeLockState state) {
        if (state == Web::ScreenWakeLockState::Released)
            m_display_sleep_inhibitor.clear();
        else if (!m_display_sleep_inhibitor.has_value())
            m_display_sleep_inhibitor = WakeLock::DisplaySleepInhibitor::create(WebView::sleep_inhibition_reason("Keeping the display awake"sv, url(), is_private()));
    };

    on_activate_tab = [this, &callbacks] { callbacks.activate_tab(callbacks.context, m_tab_id); };
    on_activate_tab_and_window = [this, &callbacks] { callbacks.show_tab(callbacks.context, m_tab_id); };

    on_input_method_state_change = [this, &callbacks] {
        auto const& state = input_method_state();
        LbInputMethodState shell_state {
            .enabled = state.is_enabled,
            .sensitive = state.is_sensitive,
            .has_caret = state.caret_rect.has_value(),
            .caret_x = state.caret_rect.has_value() ? state.caret_rect->x().value() : 0,
            .caret_y = state.caret_rect.has_value() ? state.caret_rect->y().value() : 0,
            .caret_width = state.caret_rect.has_value() ? state.caret_rect->width().value() : 0,
            .caret_height = state.caret_rect.has_value() ? state.caret_rect->height().value() : 0,
        };
        callbacks.input_method_state(callbacks.context, m_tab_id, &shell_state);
    };

    on_tab_indicator_change = [this](WebView::TabIndicator, bool) { send_tab_indicators(); };

    on_page_background_color_change = [this](Gfx::Color background) {
        if (m_reported_page_background != color_of(background))
            report_page_background();
    };

    on_crash_overlay_state_change = [this, &callbacks](bool active) {
        // The page that asked is gone, and an answer must not reach the page that replaced it.
        if (active) {
            m_pending_dialog.clear();
            ignore_permission_prompts();
        }
        callbacks.page_crash_changed(callbacks.context, m_tab_id, active, crash_overlay_is_for_memory_limit());
    };
}

void View::install_navigation_hooks()
{
    auto const& callbacks = m_engine.callbacks();

    on_title_change = [this, &callbacks](Utf16String const& title) {
        auto utf8 = title.to_byte_string();
        callbacks.title_changed(callbacks.context, m_tab_id, utf8.characters(), utf8.length());
    };

    on_url_change = [this](URL::URL const& url) {
        send_url(url);
        send_navigation_state();
        if (m_watches_site_settings)
            send_site_settings();
    };

    on_content_blocking_change = [this](WebView::ContentBlockingSnapshot const&) {
        if (m_watches_site_settings)
            send_site_settings();
    };

    on_loading_state_change = [this, &callbacks](bool is_loading) {
        callbacks.loading_changed(callbacks.context, m_tab_id, is_loading);
        send_navigation_state();
    };

    on_top_level_navigation_commit = [this] { send_navigation_state(); };

    on_browser_history_traversal_complete = [this] { send_navigation_state(); };

    on_favicon_change = [this, &callbacks](Optional<Gfx::Bitmap const&> favicon, Optional<URL::URL const&> icon_url) {
        m_favicon = {};
        if (favicon.has_value() && is_private() == WebView::IsPrivate::No) {
            Vector<URL::URL> redirect_sources;
            if (has_traversable())
                redirect_sources = traversable().active_document().favicon_redirect_sources();
            m_favicon = m_engine.places().record_favicon(url(), *favicon, icon_url, redirect_sources);
        }
        if (!favicon.has_value() || favicon->format() != Gfx::BitmapFormat::BGRA8888) {
            callbacks.favicon_changed(callbacks.context, m_tab_id, 0, 0, 0, nullptr);
            return;
        }
        callbacks.favicon_changed(callbacks.context, m_tab_id, favicon->width(), favicon->height(), favicon->pitch(), favicon->scanline_u8(0));
    };

    // Ladybird calls this when the page closes itself with window.close(), or when it finishes closing after close().
    on_close = [this] { m_engine.tab_did_close(*this); };

    // A window that a page opens becomes a tab.
    on_new_web_view = [this](Web::HTML::ActivateTab activate_tab, auto, WebView::CanonicalTraversable& traversable) -> String {
        auto view = View::create(m_engine, lb_allocate_tab_id(), is_private(), viewport_size(), m_device_pixel_ratio, traversable);
        if (view.is_error()) {
            dbgln("Lazybird: Unable to open a tab for a new window: {}", view.error());
            return {};
        }
        return m_engine.adopt_tab(view.release_value(), m_tab_id, activate_tab == Web::HTML::ActivateTab::Yes).handle();
    };
}

void View::install_pointer_hooks()
{
    auto const& callbacks = m_engine.callbacks();

    on_finish_handling_mouse_event = [this, &callbacks](Web::MouseEvent const& event, Web::EventResult result) {
        if (result != Web::EventResult::NothingToScroll || !event.browser_data)
            return;
        // Use the direction of the step that the page answered for. The fingers can change direction after that step.
        bool back = event.wheel_delta_x < 0;
        if (back ? !can_navigate_back() : !can_navigate_forward())
            return;
        // When the shell tracks the swipe, it keeps the remaining events of the gesture. So this event must end the
        // gesture for the compositor.
        auto gesture_end = event.clone_without_browser_data();
        gesture_end.wheel_delta_x = 0;
        gesture_end.wheel_delta_y = 0;
        gesture_end.wheel_tick_120ths_x = 0;
        gesture_end.wheel_tick_120ths_y = 0;
        gesture_end.scroll_gesture_phase = Web::ScrollGesturePhase::Ended;
        enqueue_input_event(move(gesture_end));
        callbacks.swipe_available(callbacks.context, m_tab_id, as<ShellGestureData>(*event.browser_data).gesture, back);
    };

    on_cursor_change = [this, &callbacks](Gfx::Cursor const& cursor) {
        if (auto const* image_cursor = cursor.get_pointer<Gfx::ImageCursor>(); image_cursor && send_image_cursor(*image_cursor))
            return;
        auto shell_cursor = cursor.visit(
            [](Gfx::StandardCursor standard_cursor) -> LbCursor {
                switch (standard_cursor) {
                case Gfx::StandardCursor::Hidden:
                    return LB_CURSOR_HIDDEN;
                case Gfx::StandardCursor::Crosshair:
                case Gfx::StandardCursor::Eyedropper:
                    return LB_CURSOR_CROSSHAIR;
                case Gfx::StandardCursor::IBeam:
                    return LB_CURSOR_IBEAM;
                case Gfx::StandardCursor::VerticalIBeam:
                    return LB_CURSOR_VERTICAL_IBEAM;
                case Gfx::StandardCursor::ResizeHorizontal:
                    return LB_CURSOR_RESIZE_HORIZONTAL;
                case Gfx::StandardCursor::ResizeVertical:
                    return LB_CURSOR_RESIZE_VERTICAL;
                case Gfx::StandardCursor::ResizeDiagonalTLBR:
                    return LB_CURSOR_RESIZE_DIAGONAL_TLBR;
                case Gfx::StandardCursor::ResizeDiagonalBLTR:
                    return LB_CURSOR_RESIZE_DIAGONAL_BLTR;
                case Gfx::StandardCursor::ResizeColumn:
                    return LB_CURSOR_RESIZE_COLUMN;
                case Gfx::StandardCursor::ResizeRow:
                    return LB_CURSOR_RESIZE_ROW;
                case Gfx::StandardCursor::Hand:
                    return LB_CURSOR_HAND;
                case Gfx::StandardCursor::DragLink:
                    return LB_CURSOR_DRAG_LINK;
                case Gfx::StandardCursor::OpenHand:
                case Gfx::StandardCursor::Move:
                    return LB_CURSOR_OPEN_HAND;
                case Gfx::StandardCursor::Drag:
                    return LB_CURSOR_CLOSED_HAND;
                case Gfx::StandardCursor::DragCopy:
                    return LB_CURSOR_DRAG_COPY;
                case Gfx::StandardCursor::Disallowed:
                    return LB_CURSOR_NOT_ALLOWED;
                case Gfx::StandardCursor::None:
                case Gfx::StandardCursor::Arrow:
                case Gfx::StandardCursor::Help:
                case Gfx::StandardCursor::Wait:
                case Gfx::StandardCursor::Progress:
                case Gfx::StandardCursor::ZoomIn:
                case Gfx::StandardCursor::ZoomOut:
                    return LB_CURSOR_ARROW;
                }
                VERIFY_NOT_REACHED();
            },
            // An image that could not be shown.
            [](Gfx::ImageCursor const&) { return LB_CURSOR_ARROW; });
        callbacks.cursor_changed(callbacks.context, m_tab_id, shell_cursor);
    };

    on_link_hover = [this, &callbacks](URL::URL const& url) {
        auto serialized = url.serialize();
        auto bytes = serialized.bytes_as_string_view();
        callbacks.link_hovered(callbacks.context, m_tab_id, bytes.characters_without_null_termination(), bytes.length());
    };

    on_link_unhover = [this, &callbacks] {
        callbacks.link_hovered(callbacks.context, m_tab_id, nullptr, 0);
    };

    on_show_validation_message = [this, &callbacks](Gfx::IntPoint position, Utf16String const& message) {
        auto utf8 = message.to_byte_string();
        callbacks.validation_message(callbacks.context, m_tab_id, position.x(), position.y(), utf8.characters(), utf8.length());
    };

    on_enter_tooltip_area = [this, &callbacks](ByteString const& text) {
        callbacks.tooltip_changed(callbacks.context, m_tab_id, m_last_mouse_position.x(), m_last_mouse_position.y(), text.characters(), text.length());
    };

    on_leave_tooltip_area = [this, &callbacks] {
        callbacks.tooltip_changed(callbacks.context, m_tab_id, 0, 0, nullptr, 0);
    };
    on_pointer_lock_change = [this, &callbacks](bool locked, String const& host) {
        callbacks.pointer_lock_changed(callbacks.context, m_tab_id, locked, lb_string(host));
    };

    on_refresh_extension_menu = [this](u64 menu_id, WebView::ExtensionMenu const& menu) {
        // The shell shows no icons in these menus, and an update would close an open submenu.
        if (!menu.icons_only)
            send_extension_menu(menu_id, menu);
    };

    // Without the hook, Ladybird finds no text to look up, and leaves the lookup out of the context menu.
#ifdef AK_OS_MACOS
    on_request_dictionary_lookup = [this](WebView::DictionaryLookup const& lookup, Gfx::IntPoint position) {
        send_dictionary_lookup(lookup, position);
    };
#endif
}

void View::look_up(Gfx::IntPoint position)
{
    look_up_selected_text_at(position);
}

void View::send_dictionary_lookup(WebView::DictionaryLookup const& lookup, Gfx::IntPoint position)
{
    auto style = lookup.style.value_or(WebView::DictionaryLookupTextStyle {});
    LbDictionaryLookup shell_lookup {
        .text = lb_string(lookup.text),
        .has_style = lookup.style.has_value(),
        .font_family = lb_string(style.font_family),
        .weight = style.weight,
        .italic = style.slope != 0,
        .point_size = style.ui_point_size,
        .optical_size = style.optical_size.value_or(0),
        .x = position.x(),
        .y = position.y(),
    };
    auto const& callbacks = m_engine.callbacks();
    callbacks.dictionary_lookup(callbacks.context, m_tab_id, &shell_lookup);
}

void View::install_window_hooks()
{
    // The shell sets the size of a tab. So ignore the requests of the page to move or resize its window.
    on_resize_window = [](auto) { };

    on_reposition_window = [](auto) { };

    on_maximize_window = [] { };

    on_restore_window = [] { };

    on_minimize_window = [] { };

    on_fullscreen_window = [this] { set_is_fullscreen(Web::ViewportIsFullscreen::Yes); };

    on_exit_fullscreen_window = [this] { set_is_fullscreen(Web::ViewportIsFullscreen::No); };
}

void View::install_picker_hooks()
{
    auto const& callbacks = m_engine.callbacks();

    on_request_select_dropdown = [this](Gfx::IntRect select_rect, float, Vector<Web::HTML::SelectItem> items) {
        send_select_dropdown(++m_select_dropdown_id, select_rect, items);
    };

    // New options for the dropdown that is open, so an answer that is on its way still counts.
    on_update_select_dropdown = [this](Gfx::IntRect select_rect, float, Vector<Web::HTML::SelectItem> items) {
        send_select_dropdown(m_select_dropdown_id, select_rect, items);
    };

    on_close_select_dropdown = [this, &callbacks] {
        callbacks.select_dropdown_closed(callbacks.context, m_tab_id);
    };

    on_request_file_picker = [this, &callbacks](Web::HTML::FileFilter const& accepted_file_types, Web::HTML::AllowMultipleFiles allow_multiple_files) {
        Vector<ByteString> accept;
        for (auto const& filter : accepted_file_types.filters) {
            filter.visit(
                [&](Web::HTML::FileFilter::FileType type) {
                    switch (type) {
                    case Web::HTML::FileFilter::FileType::Audio:
                        accept.append("audio/*"sv);
                        break;
                    case Web::HTML::FileFilter::FileType::Image:
                        accept.append("image/*"sv);
                        break;
                    case Web::HTML::FileFilter::FileType::Video:
                        accept.append("video/*"sv);
                        break;
                    }
                },
                [&](Web::HTML::FileFilter::MimeType const& mime_type) { accept.append(mime_type.value.to_byte_string()); },
                [&](Web::HTML::FileFilter::Extension const& extension) { accept.append(ByteString::formatted(".{}", extension.value)); });
        }
        Vector<LbString> accept_strings;
        for (auto const& type : accept)
            accept_strings.append({ type.characters(), type.length() });
        callbacks.file_picker(callbacks.context, m_tab_id, allow_multiple_files == Web::HTML::AllowMultipleFiles::Yes, accept_strings.data(), accept_strings.size());
    };

    on_request_date_picker = [this, &callbacks](Utf16String const& input_type, Utf16String const& value, Utf16String const& minimum, Utf16String const& maximum) {
        auto type = input_type.to_byte_string();
        auto current = value.to_byte_string();
        auto min = minimum.to_byte_string();
        auto max = maximum.to_byte_string();
        auto lb = [](ByteString const& string) { return LbString { string.characters(), string.length() }; };
        callbacks.date_picker(callbacks.context, m_tab_id, lb(type), lb(current), lb(min), lb(max));
    };

    on_withdraw_file_picker = [this] { send_question_withdrawn(LB_PAGE_QUESTION_FILE_PICKER); };
    on_withdraw_date_picker = [this] { send_question_withdrawn(LB_PAGE_QUESTION_DATE_PICKER); };
    on_withdraw_color_picker = [this] { send_question_withdrawn(LB_PAGE_QUESTION_COLOR_PICKER); };

    on_request_color_picker = [this, &callbacks](u64 picker_id, Color current_color) {
        callbacks.color_picker(callbacks.context, m_tab_id, picker_id, color_of(current_color));
    };
}

void View::install_prompt_hooks()
{
    auto const& callbacks = m_engine.callbacks();

    on_request_permission = [this](WebView::PermissionPromptRequest const& request, WebView::PermissionPromptCallback callback) {
        send_permission_prompt(request, move(callback));
    };

    on_cancel_permission_prompts = [this] { withdraw_permission_prompts(); };

    on_request_external_url_confirmation = [this, &callbacks](URL::URL const& url, URL::Origin const& initiator_origin, WebView::ExternalURLHandler const& handler, Function<void(bool)> on_complete) {
        // The view keeps one question at a time. If the shell did not answer the previous question, answer it with no.
        if (m_external_url_question.has_value())
            m_external_url_question.release_value().callback(false);
        auto id = m_next_question_id++;
        m_external_url_question = PendingQuestion { .id = id, .callback = move(on_complete) };
        auto serialized_url = url.serialize().to_byte_string();
        auto initiator = initiator_origin.is_opaque() ? ByteString {} : initiator_origin.serialize().to_byte_string();
        auto application = handler.application_name().to_byte_string();
        auto lb = [](ByteString const& string) { return LbString { string.characters(), string.length() }; };
        callbacks.external_url_confirmation(callbacks.context, m_tab_id, id, lb(serialized_url), lb(initiator), lb(application));
    };

    on_request_authentication = [this, &callbacks](AuthenticationRequestId id, URL::URL const& url, NavigatesTopLevelTraversable navigates_top_level_traversable) {
        auto other_site = navigates_top_level_traversable == NavigatesTopLevelTraversable::No && !url.origin().is_same_site(this->url().origin());
        auto not_private = Web::SecureContexts::is_url_potentially_trustworthy(url) != Web::SecureContexts::Trustworthiness::PotentiallyTrustworthy;
        auto origin = url.origin().serialize().to_byte_string();
        callbacks.authentication(callbacks.context, m_tab_id, id, LbString { origin.characters(), origin.length() }, other_site, not_private);
    };
    on_cancel_authentication_request = [this, &callbacks](AuthenticationRequestId id) {
        callbacks.authentication_cancelled(callbacks.context, m_tab_id, id);
    };

    on_request_paste_confirmation = [this, &callbacks](Function<void(bool)> on_answer) {
        if (m_paste_question.has_value())
            m_paste_question.release_value().callback(false);
        auto id = m_next_question_id++;
        m_paste_question = PendingQuestion { .id = id, .callback = move(on_answer) };
        callbacks.paste_confirmation(callbacks.context, m_tab_id, id, m_last_mouse_position.x(), m_last_mouse_position.y());
    };

    on_cancel_paste_confirmation = [this, &callbacks] {
        if (!m_paste_question.has_value())
            return;
        auto id = m_paste_question->id;
        m_paste_question.clear();
        callbacks.paste_confirmation_cancelled(callbacks.context, m_tab_id, id);
    };
}

void View::report_page_background()
{
    auto color = color_of(page_background_color());
    m_reported_page_background = color;
    auto const& callbacks = m_engine.callbacks();
    callbacks.page_background_changed(callbacks.context, m_tab_id, color);
}

void View::did_visit_page(URL::URL const& url, Optional<String> const& title, WebView::HistoryVisitTransition transition)
{
    if (is_private() == WebView::IsPrivate::No)
        m_engine.places().record_visit(url, title, transition);
}

void View::did_change_visited_page_title(URL::URL const& url, String const& title)
{
    if (is_private() == WebView::IsPrivate::No)
        m_engine.places().record_title(url, title);
}

void View::read_clipboard_item(Function<void(Web::Clipboard::SystemClipboardItem)> on_read) const
{
    WebView::Application::the().read_clipboard_item(move(on_read));
}

void View::send_dialog(Dialog dialog)
{
    m_pending_dialog = dialog.kind;
    if (!m_shown_in_shell) {
        m_held_dialog = move(dialog);
        return;
    }
    auto const& callbacks = m_engine.callbacks();
    callbacks.dialog(callbacks.context, m_tab_id, dialog.kind, lb_string(dialog.frame_origin), lb_string(dialog.message), lb_string(dialog.default_text));
}

void View::release_held_dialog()
{
    m_shown_in_shell = true;
    if (auto held = exchange(m_held_dialog, {}); held.has_value())
        send_dialog(held.release_value());
}

Optional<ByteString> View::frame_origin_for_dialog(URL::Origin const& origin) const
{
    auto page_origin = url().origin();
    if (origin.is_same_origin(page_origin))
        return {};
    if (!origin.is_opaque())
        return origin.serialize().to_byte_string();
    // Each opaque origin differs from every other, also from the one that the page's own URL gives here.
    if (page_origin.is_opaque())
        return {};
    return ByteString::empty();
}

void View::install_dialog_hooks()
{
    on_request_alert = [this](URL::Origin const& origin, Utf16String const& message) {
        if (m_asking_to_close) {
            alert_closed();
            return;
        }
        send_dialog({ LB_DIALOG_ALERT, frame_origin_for_dialog(origin), message.to_byte_string(), {} });
    };
    on_request_confirm = [this](URL::Origin const& origin, Utf16String const& message) {
        if (m_asking_to_close) {
            confirm_closed(false);
            return;
        }
        send_dialog({ LB_DIALOG_CONFIRM, frame_origin_for_dialog(origin), message.to_byte_string(), {} });
    };
    on_request_prompt = [this](URL::Origin const& origin, Utf16String const& message, Utf16String const& default_text) {
        if (m_asking_to_close) {
            prompt_closed({});
            return;
        }
        send_dialog({ LB_DIALOG_PROMPT, frame_origin_for_dialog(origin), message.to_byte_string(), default_text.to_byte_string() });
    };
    on_request_before_unload = [this](String const&, Function<void(bool)> on_complete) {
        // The shell closes a tab only after the page could ask, or with its window.
        if (m_closing) {
            on_complete(true);
            return;
        }
        m_before_unload_callback = move(on_complete);
        send_dialog({ LB_DIALOG_BEFORE_UNLOAD, {}, {}, {} });
    };
    on_withdraw_dialog = [this] {
        m_pending_dialog.clear();
        m_held_dialog.clear();
        m_before_unload_callback = nullptr;
        send_question_withdrawn(LB_PAGE_QUESTION_DIALOG);
    };
}

void View::send_question_withdrawn(LbPageQuestion kind)
{
    auto const& callbacks = m_engine.callbacks();
    callbacks.question_withdrawn(callbacks.context, m_tab_id, kind);
}

void View::dialog_closed(bool accepted, Optional<ByteString> text)
{
    if (!m_pending_dialog.has_value())
        return;
    auto kind = m_pending_dialog.release_value();
    switch (kind) {
    case LB_DIALOG_ALERT:
        alert_closed();
        break;
    case LB_DIALOG_CONFIRM:
        confirm_closed(accepted);
        break;
    case LB_DIALOG_PROMPT:
        if (accepted)
            prompt_closed(Utf16String::from_utf8_with_replacement_character(text.value_or({})));
        else
            prompt_closed({});
        break;
    case LB_DIALOG_BEFORE_UNLOAD:
        if (auto callback = move(m_before_unload_callback))
            callback(accepted);
        break;
    }
}

View::~View() = default;

void View::resize(Web::DevicePixelSize viewport_size, double device_pixel_ratio)
{
    if (viewport_size == m_viewport_size && device_pixel_ratio == m_device_pixel_ratio)
        return;
    m_device_pixel_ratio = device_pixel_ratio;
    reset_viewport_size(viewport_size);
}

void View::set_active(bool active)
{
    set_current_tab_of_window(active);
    set_system_visibility_state(active ? Web::HTML::VisibilityState::Visible : Web::HTML::VisibilityState::Hidden);
    if (active) {
        // The shell drops the frames of the tabs that it does not show. So send the frame of this tab again.
        send_frame();
        send_navigation_state();
    }
}

void View::close()
{
    if (m_closing)
        return;
    m_closing = true;
    // The page already had its beforeunload event when it let the user close the tab.
    if (still_agrees_to_close())
        force_close();
    else
        request_close();
    // The tab must close also when the page does not answer.
    schedule_forced_close();
}

void View::ask_to_close()
{
    m_asking_to_close = true;
    request_close_preflight([this, documents = traversable().active_document_ids()](bool may_close) mutable {
        m_asking_to_close = false;
        m_documents_that_agreed_to_close = may_close ? move(documents) : Vector<Web::HTML::CrossProcessId> {};
        auto const& callbacks = m_engine.callbacks();
        callbacks.close_answered(callbacks.context, m_tab_id, may_close);
    });
}

bool View::still_agrees_to_close()
{
    return !m_documents_that_agreed_to_close.is_empty() && m_documents_that_agreed_to_close == traversable().active_document_ids();
}

void View::close_to_discard()
{
    m_discarding = true;
    close();
}

bool View::supports_discarding() const
{
    return !m_is_extension_popup && !m_is_picture_in_picture && !m_extension_sidebar_window.has_value();
}

void View::did_request_discard(u64 generation)
{
    m_engine.discard_tab(*this, generation);
}

Optional<StringView> View::unload_by_user_or_explain()
{
    auto now = MonotonicTime::now();
    if (other_tabs_to_unload_by_user(now).has_value()) {
        unload_by_user();
        return {};
    }

    using WebView::DiscardBlockers;
    struct Reason {
        DiscardBlockers blocker;
        StringView text;
    };
    // These are the reasons that keep a tab that the user asks to unload. Ladybird's process manager says the same.
    static constexpr Array reasons {
        Reason { DiscardBlockers::NotRestorable, "A private window does not keep the history that brings the tab back."sv },
        Reason { DiscardBlockers::Visible, "The tab is visible."sv },
        Reason { DiscardBlockers::Pinned, "The tab is pinned."sv },
        Reason { DiscardBlockers::Loading, "The tab is loading."sv },
        Reason { DiscardBlockers::Crashed, "The tab crashed."sv },
        Reason { DiscardBlockers::DevToolsConnected, "The developer tools are open for the tab."sv },
        Reason { DiscardBlockers::UserEdits, "You typed into the page. Nothing would bring back what you typed."sv },
        Reason { DiscardBlockers::AwaitingPermissionPrompt, "The page waits for you to answer a permission request."sv },
    };
    auto blockers = discard_blockers(DiscardReason::UserRequest, now);
    for (auto const& reason : reasons) {
        if (has_flag(blockers, reason.blocker))
            return reason.text;
    }
    // A process ends only when it shows no other page. Unloading the tab would free no memory.
    return "Another open tab uses the same process. Unloading this tab would free no memory."sv;
}

void View::did_accept_presented_backing_store(i32, Gfx::IntRect)
{
    send_frame();
}

void View::did_present_frame_in_remote_layer(Gfx::IntSize size, double device_pixel_ratio)
{
    if (exchange(m_has_presented_in_remote_layer, true))
        return;
    dbgln("Lazybird: Tab {} presents {}x{} frames at {}x in the remote layer", m_tab_id, size.width(), size.height(), device_pixel_ratio);
}

void View::send_frame()
{
    if (m_engine.shows_remote_layer())
        return;
    auto frame = backing_stores().displayed_frame();
    if (!frame.has_value() || !frame->shared_image_buffer)
        return;
    auto bitmap = frame->shared_image_buffer->bitmap_if_present();
    if (!bitmap)
        return;

    auto width = min(frame->size.width(), bitmap->width());
    auto height = min(frame->size.height(), bitmap->height());
    if (width <= 0 || height <= 0)
        return;

    switch (bitmap->format()) {
    case Gfx::BitmapFormat::BGRx8888:
    case Gfx::BitmapFormat::BGRA8888:
        break;
    case Gfx::BitmapFormat::RGBx8888:
    case Gfx::BitmapFormat::RGBA8888:
    case Gfx::BitmapFormat::Invalid:
        dbgln("Lazybird: Frames in {} are not supported", Gfx::bitmap_format_name(bitmap->format()));
        return;
    }

    // The page paints its canvas color under its content. So the frames are opaque, even when their format has alpha.
    auto const& callbacks = m_engine.callbacks();
    callbacks.frame(callbacks.context, m_tab_id, width, height, bitmap->pitch(), bitmap->scanline_u8(0), true, frame->device_pixel_ratio);
}

// FIXME: Ladybird sends the display's refresh rate to the Compositor only when the UI sets it, which a page that comes
//        later, as after a navigation to another site, never gets. The Compositor then paces the page to 60 frames a
//        second. Send it to each new page until Ladybird does.
void View::prepare_page_for_navigable(WebView::WebContentPage& page)
{
    WebView::HeadlessWebView::prepare_page_for_navigable(page);
    update_compositor_display_metadata(page);
}

bool View::send_image_cursor(Gfx::ImageCursor const& image_cursor) const
{
    auto const* bitmap = image_cursor.bitmap.bitmap();
    if (!bitmap || bitmap->width() <= 0 || bitmap->height() <= 0)
        return false;
    bool swap = false;
    bool opaque = false;
    switch (bitmap->format()) {
    case Gfx::BitmapFormat::BGRA8888:
        break;
    case Gfx::BitmapFormat::BGRx8888:
        opaque = true;
        break;
    case Gfx::BitmapFormat::RGBA8888:
        swap = true;
        break;
    case Gfx::BitmapFormat::RGBx8888:
        swap = true;
        opaque = true;
        break;
    case Gfx::BitmapFormat::Invalid:
        return false;
    }
    bool premultiplied = !opaque && bitmap->alpha_type() == Gfx::AlphaType::Premultiplied;

    Vector<u8> pixels;
    pixels.resize(static_cast<size_t>(bitmap->width()) * bitmap->height() * 4);
    for (int y = 0; y < bitmap->height(); ++y) {
        auto const* row = bitmap->scanline_u8(y);
        auto* out = pixels.data() + static_cast<size_t>(y) * bitmap->width() * 4;
        for (int x = 0; x < bitmap->width(); ++x) {
            u8 blue = row[x * 4 + (swap ? 2 : 0)];
            u8 green = row[x * 4 + 1];
            u8 red = row[x * 4 + (swap ? 0 : 2)];
            u8 alpha = opaque ? 255 : row[x * 4 + 3];
            if (premultiplied && alpha != 0 && alpha != 255) {
                blue = static_cast<u8>(min(255, blue * 255 / alpha));
                green = static_cast<u8>(min(255, green * 255 / alpha));
                red = static_cast<u8>(min(255, red * 255 / alpha));
            }
            out[x * 4 + 0] = blue;
            out[x * 4 + 1] = green;
            out[x * 4 + 2] = red;
            out[x * 4 + 3] = alpha;
        }
    }

    auto const& callbacks = m_engine.callbacks();
    callbacks.image_cursor_changed(callbacks.context, m_tab_id, bitmap->width(), bitmap->height(), pixels.data(), image_cursor.hotspot.x(), image_cursor.hotspot.y());
    return true;
}

void View::send_navigation_state()
{
    auto can_go_back = can_navigate_back();
    auto can_go_forward = can_navigate_forward();
    if (m_reported_can_go_back == can_go_back && m_reported_can_go_forward == can_go_forward)
        return;
    m_reported_can_go_back = can_go_back;
    m_reported_can_go_forward = can_go_forward;

    auto const& callbacks = m_engine.callbacks();
    callbacks.navigation_changed(callbacks.context, m_tab_id, can_go_back, can_go_forward);
}

void View::send_url(URL::URL const& url)
{
    auto const& callbacks = m_engine.callbacks();
    auto serialized = url.serialize();
    auto address_text = WebView::url_for_editing(url);
    auto display_text = WebView::url_for_display(url);
    auto host = url.host();
    ByteString host_text;
    if (host.has_value())
        host_text = url.port().has_value() ? ByteString::formatted("{}:{}", url.serialized_host(), *url.port()) : ByteString { url.serialized_host() };

    LbPageAddress address {
        .url = lb_string(serialized.bytes_as_string_view()),
        .address_text = lb_string(address_text.bytes_as_string_view()),
        .display_text = lb_string(display_text.bytes_as_string_view()),
        .host = lb_string(host_text),
        // Pages from this machine do not cross the network. So plain HTTP is safe for them.
        .is_insecure = url.scheme() == "http"sv && host.has_value() && !host->is_loopback_or_localhost(),
    };
    callbacks.url_changed(callbacks.context, m_tab_id, &address);
}

void View::send_state()
{
    auto const& callbacks = m_engine.callbacks();
    send_url(url());
    if (!title().is_empty()) {
        auto title_utf8 = title().to_byte_string();
        callbacks.title_changed(callbacks.context, m_tab_id, title_utf8.characters(), title_utf8.length());
    }
    callbacks.loading_changed(callbacks.context, m_tab_id, is_loading());
    m_reported_can_go_back.clear();
    m_reported_can_go_forward.clear();
    send_navigation_state();
    callbacks.zoom_changed(callbacks.context, m_tab_id, zoom_level());
    m_reported_indicators.clear();
    send_tab_indicators();
}

void View::set_muted(bool muted)
{
    set_page_mute_state(muted ? Web::HTML::MuteState::Muted : Web::HTML::MuteState::Unmuted);
    send_tab_indicators();
}

void View::answer_external_url(u64 request_id, bool accepted)
{
    if (!m_external_url_question.has_value() || m_external_url_question->id != request_id)
        return;
    auto question = m_external_url_question.release_value();
    question.callback(accepted);
}

void View::answer_paste(u64 request_id, bool accepted)
{
    if (!m_paste_question.has_value() || m_paste_question->id != request_id)
        return;
    auto question = m_paste_question.release_value();
    question.callback(accepted);
}

void View::send_tab_indicators()
{
    u32 indicators = 0;
    if (tab_indicator_visible(WebView::TabIndicator::PlayingAudio))
        indicators |= LB_TAB_INDICATOR_PLAYING_AUDIO;
    if (tab_indicator_visible(WebView::TabIndicator::UsingLocation))
        indicators |= LB_TAB_INDICATOR_USING_LOCATION;
    if (tab_indicator_visible(WebView::TabIndicator::UsingMicrophone))
        indicators |= LB_TAB_INDICATOR_USING_MICROPHONE;
    if (tab_indicator_visible(WebView::TabIndicator::UsingCamera))
        indicators |= LB_TAB_INDICATOR_USING_CAMERA;
    if (tab_indicator_visible(WebView::TabIndicator::SharingDisplay))
        indicators |= LB_TAB_INDICATOR_SHARING_DISPLAY;
    send_shared_displays();
    m_engine.location_use_may_have_changed();
    bool muted = page_mute_state() == Web::HTML::MuteState::Muted;
    if (m_reported_indicators == indicators && m_reported_muted == muted)
        return;
    m_reported_indicators = indicators;
    m_reported_muted = muted;

    auto const& callbacks = m_engine.callbacks();
    callbacks.tab_indicators_changed(callbacks.context, m_tab_id, indicators, muted);
}

void View::send_shared_displays()
{
    // Ladybird keeps the sources after the sharing ends, while the indicator lingers. The shell shows them as long as
    // it shows the indicator.
    Vector<ScreenCapture::SourceDescription> displays;
    if (tab_indicator_visible(WebView::TabIndicator::SharingDisplay))
        displays = shared_display_sources();
    auto is_reported = [&] {
        if (displays.size() != m_reported_shared_displays.size())
            return false;
        for (size_t i = 0; i < displays.size(); ++i) {
            if (displays[i].kind != m_reported_shared_displays[i].kind || displays[i].label != m_reported_shared_displays[i].label)
                return false;
        }
        return true;
    };
    if (is_reported())
        return;

    Vector<LbSharedDisplay> shell_displays;
    shell_displays.ensure_capacity(displays.size());
    for (auto const& display : displays) {
        shell_displays.unchecked_append({
            .kind = static_cast<uint32_t>(display.kind == ScreenCapture::SurfaceKind::Window ? LB_SHARED_DISPLAY_WINDOW : LB_SHARED_DISPLAY_SCREEN),
            .label = lb_string(display.label),
        });
    }
    auto const& callbacks = m_engine.callbacks();
    callbacks.display_sharing_changed(callbacks.context, m_tab_id, shell_displays.data(), shell_displays.size());
    m_reported_shared_displays = move(displays);
}

void View::did_change_state()
{
    HeadlessWebView::did_change_state();
    // An extension can mute the tab. The view learns about it only here.
    send_tab_indicators();
}

void View::update_zoom()
{
    HeadlessWebView::update_zoom();
    auto const& callbacks = m_engine.callbacks();
    callbacks.zoom_changed(callbacks.context, m_tab_id, zoom_level());
}

WebView::ViewImplementation* View::create_view_for_new_tab_or_window(WebView::IsPrivate is_private)
{
    auto view = View::create(m_engine, lb_allocate_tab_id(), is_private, viewport_size(), m_device_pixel_ratio);
    if (view.is_error()) {
        dbgln("Lazybird: Unable to open a tab: {}", view.error());
        return nullptr;
    }
    auto activates = m_activates_new_tab && !exchange(m_last_click_opens_background_tab, false);
    return &m_engine.adopt_tab(view.release_value(), m_tab_id, activates, m_opens_new_window ? Engine::InNewWindow::Yes : Engine::InNewWindow::No);
}

void View::did_change_session_history(WebView::SessionHistorySnapshot const&, URL::URL const&)
{
    m_engine.tab_history_changed(m_tab_id);
}

void View::answer_select_dropdown(u64 request_id, Optional<u32> item_id)
{
    // The answer can be to a dropdown that the page closed since.
    if (request_id == m_select_dropdown_id)
        select_dropdown_closed(item_id);
}

void View::send_select_dropdown(u64 request_id, Gfx::IntRect select_rect, Vector<Web::HTML::SelectItem> const& items)
{
    // These variables keep the strings that the shell reads alive during the call. A ByteString keeps its characters in
    // place when the vector grows.
    Vector<ByteString> strings;
    Vector<LbSelectItem> shell_items;

    auto add_string = [&](Utf16String const& string) {
        strings.append(string.to_byte_string());
        return lb_string(strings.last().view());
    };
    auto add_item = [&](LbSelectItemKind kind, u32 id, bool selected, bool disabled, bool in_group, LbString label, LbString value) {
        shell_items.append({
            .kind = static_cast<uint32_t>(kind),
            .id = id,
            .selected = selected,
            .disabled = disabled,
            .in_group = in_group,
            .label = label,
            .value = value,
        });
    };
    auto add_option = [&](Web::HTML::SelectItemOption const& option, bool in_group) {
        add_item(LB_SELECT_ITEM_OPTION, option.id, option.selected, option.disabled, in_group, add_string(option.label), add_string(option.value));
    };

    for (auto const& item : items) {
        item.visit(
            [&](Web::HTML::SelectItemOption const& option) { add_option(option, false); },
            [&](Web::HTML::SelectItemOptionGroup const& group) {
                add_item(LB_SELECT_ITEM_GROUP, 0, false, false, false, add_string(group.label), {});
                for (auto const& option : group.items)
                    add_option(option, true);
            },
            [&](Web::HTML::SelectItemSeparator const&) {
                add_item(LB_SELECT_ITEM_SEPARATOR, 0, false, false, false, {}, {});
            },
            [&](Web::HTML::DataListSuggestion const& suggestion) {
                add_item(LB_SELECT_ITEM_SUGGESTION, suggestion.id, suggestion.highlighted, false, false, add_string(suggestion.label), add_string(suggestion.value));
            });
    }

    auto const& callbacks = m_engine.callbacks();
    callbacks.select_dropdown(callbacks.context, m_tab_id, request_id,
        static_cast<float>(select_rect.x()), static_cast<float>(select_rect.y()),
        static_cast<float>(select_rect.width()), static_cast<float>(select_rect.height()),
        shell_items.data(), shell_items.size());
}

// In pixels of the frame.
static constexpr int MAXIMUM_PREVIEW_WIDTH = 480;

void View::send_session_history(bool back)
{
    auto items = session_history_traversal_items(back ? -1 : 1);
    // These keep the strings that the shell reads alive during the call.
    Vector<ByteString> strings;
    strings.ensure_capacity(items.size() * 2);
    Vector<LbSessionHistoryEntry> entries;
    entries.ensure_capacity(items.size());
    for (auto const& item : items) {
        Optional<String> title;
        if (is_private() == WebView::IsPrivate::No) {
            if (auto entry = m_engine.places().history().entry_for_url(item.url); entry.has_value())
                title = move(entry->title);
        }
        strings.unchecked_append(item.url.serialize().to_byte_string());
        auto url = lb_string(strings.last().view());
        LbString title_string { nullptr, 0 };
        if (title.has_value() && !title->is_empty()) {
            strings.unchecked_append(title->to_byte_string());
            title_string = lb_string(strings.last().view());
        }
        entries.unchecked_append({ .step = item.step, .url = url, .title = title_string });
    }
    auto const& callbacks = m_engine.callbacks();
    callbacks.session_history(callbacks.context, m_tab_id, back, entries.data(), entries.size());
}

void View::request_preview()
{
    take_frame_snapshot([this, weak_this = make_weak_ptr<View>()](Optional<Gfx::ShareableBitmap> snapshot) {
        if (!weak_this)
            return;
        auto const& callbacks = m_engine.callbacks();
        auto const* bitmap = snapshot.has_value() && snapshot->is_valid() ? snapshot->bitmap() : nullptr;
        if (!bitmap || (bitmap->format() != Gfx::BitmapFormat::BGRx8888 && bitmap->format() != Gfx::BitmapFormat::BGRA8888)) {
            callbacks.tab_preview(callbacks.context, m_tab_id, 0, 0, 0, nullptr);
            return;
        }
        auto factor = max(1, (bitmap->width() + MAXIMUM_PREVIEW_WIDTH - 1) / MAXIMUM_PREVIEW_WIDTH);
        auto width = bitmap->width() / factor;
        auto height = bitmap->height() / factor;
        if (width <= 0 || height <= 0) {
            callbacks.tab_preview(callbacks.context, m_tab_id, 0, 0, 0, nullptr);
            return;
        }
        Vector<u8> pixels;
        pixels.resize(static_cast<size_t>(width) * height * 4);
        auto area = static_cast<u32>(factor * factor);
        for (int y = 0; y < height; ++y) {
            for (int x = 0; x < width; ++x) {
                u32 sums[3] = { 0, 0, 0 };
                for (int dy = 0; dy < factor; ++dy) {
                    auto const* row = bitmap->scanline_u8(y * factor + dy) + x * factor * 4;
                    for (int dx = 0; dx < factor; ++dx) {
                        for (int channel = 0; channel < 3; ++channel)
                            sums[channel] += row[dx * 4 + channel];
                    }
                }
                auto* out = pixels.data() + (static_cast<size_t>(y) * width + x) * 4;
                for (int channel = 0; channel < 3; ++channel)
                    out[channel] = static_cast<u8>(sums[channel] / area);
                // The frames are opaque, even when their format has alpha.
                out[3] = 255;
            }
        }
        callbacks.tab_preview(callbacks.context, m_tab_id, width, height, static_cast<size_t>(width) * 4, pixels.data());
    });
}

void View::capture_screenshot(u64 request_id, bool full_page)
{
    auto send_part_shown = [this, weak_this = make_weak_ptr<View>(), request_id, full_page](Optional<Gfx::ShareableBitmap> screenshot) {
        if (!weak_this)
            return;
        auto const* bitmap = screenshot.has_value() && screenshot->is_valid() ? screenshot->bitmap() : nullptr;
        auto size = bitmap ? bitmap->size() : Gfx::IntSize {};
        if (!full_page) {
            auto viewport = viewport_size().to_type<int>();
            size = { min(size.width(), viewport.width()), min(size.height(), viewport.height()) };
        }
        send_screenshot(request_id, bitmap, size);
    };

    // take_frame_snapshot() would be cheaper for what the page shows, but the Compositor leaves the iframes out of it
    // when a remote layer shows the page. Without `full_page`, the page paints all of the document, from the top left
    // of the viewport.
    auto screenshot_id = WebView::Application::the().request_screenshot(page(), move(send_part_shown));
    page().async_take_document_screenshot(screenshot_id, !full_page);
}

void View::send_screenshot(u64 request_id, Gfx::Bitmap const* bitmap, Gfx::IntSize size)
{
    auto const& callbacks = m_engine.callbacks();
    if (!bitmap || size.is_empty()
        || (bitmap->format() != Gfx::BitmapFormat::BGRx8888 && bitmap->format() != Gfx::BitmapFormat::BGRA8888)) {
        callbacks.screenshot(callbacks.context, m_tab_id, request_id, 0, 0, 0, nullptr);
        return;
    }
    callbacks.screenshot(callbacks.context, m_tab_id, request_id, size.width(), size.height(), bitmap->pitch(), bitmap->scanline_u8(0));
}

void View::evaluate(u64 request_id, ByteString const& script)
{
    auto source = String::from_utf8(script.view());
    if (source.is_error()) {
        m_engine.callbacks().script_result(m_engine.callbacks().context, m_tab_id, request_id, nullptr, 0);
        return;
    }
    js_console_input(source.release_value(), [this, request_id](ErrorOr<WebView::DebuggerValue> result) {
        auto const& callbacks = m_engine.callbacks();
        if (result.is_error() || result.value().type != WebView::DebuggerValueType::String) {
            callbacks.script_result(callbacks.context, m_tab_id, request_id, nullptr, 0);
            return;
        }
        auto text = result.value().text.to_utf8();
        callbacks.script_result(callbacks.context, m_tab_id, request_id, text.bytes_as_string_view().characters_without_null_termination(), text.bytes().size());
    });
}

void View::run_script(ByteString const& script)
{
    auto source = String::from_utf8(script.view());
    if (source.is_error())
        return;
    run_javascript(source.release_value());
}

}
