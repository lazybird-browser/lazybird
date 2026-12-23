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
#include <LibURL/Parser.h>
#include <LibWebCommon/HTML/FileFilter.h>
#include <LibWebCommon/HTML/SelectItem.h>
#include <LibWebCommon/HTML/SelectedFile.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/SecureContexts/AbstractOperations.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/WebView/Debugger.h>
#include <LibWebCommon/WebView/DictionaryLookup.h>
#include <LibWebView/Application.h>
#include <LibWebView/CaptureAuthorizer.h>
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
    view->set_presents_from_cpu_memory(false);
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
        if (favicon.has_value() && is_private() == WebView::IsPrivate::No)
            m_engine.places().record_favicon(url(), *favicon, icon_url);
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

    on_request_select_dropdown = [this](u64 request_id, Gfx::IntRect select_rect, float, Vector<Web::HTML::SelectItem> items) {
        send_select_dropdown(request_id, select_rect, items);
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

    on_request_color_picker = [this, &callbacks](Color current_color) {
        callbacks.color_picker(callbacks.context, m_tab_id, color_of(current_color));
    };
}

void View::install_prompt_hooks()
{
    auto const& callbacks = m_engine.callbacks();

    on_request_permission = [this](WebView::PermissionPromptRequest const& request, WebView::PermissionPromptCallback callback) {
        send_permission_prompt(request, move(callback));
    };

    on_cancel_permission_prompts = [this, &callbacks](ReadonlySpan<WebView::PermissionPromptRequest> requests) {
        for (auto const& request : requests) {
            auto index = m_permission_prompts.find_first_index_if([&](auto const& pending) { return pending.request.is_same_request_as(request); });
            if (!index.has_value())
                continue;
            auto pending = m_permission_prompts.take(*index);
            callbacks.permission_prompt_cancelled(callbacks.context, m_tab_id, pending.id);
        }
    };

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

void View::send_dialog(LbDialogKind kind, ByteString const& message, ByteString const& default_text)
{
    m_pending_dialog = kind;
    if (!m_shown_in_shell) {
        m_held_dialog = HeldDialog { kind, message, default_text };
        return;
    }
    auto const& callbacks = m_engine.callbacks();
    callbacks.dialog(callbacks.context, m_tab_id, kind, { message.characters(), message.length() }, { default_text.characters(), default_text.length() });
}

void View::release_held_dialog()
{
    m_shown_in_shell = true;
    if (auto held = exchange(m_held_dialog, {}); held.has_value())
        send_dialog(held->kind, held->message, held->default_text);
}

static LbPermission lb_permission_of(Web::Permissions::PermissionName name)
{
    switch (name) {
    case Web::Permissions::PermissionName::Camera:
        return LB_PERMISSION_CAMERA;
    case Web::Permissions::PermissionName::Geolocation:
        return LB_PERMISSION_GEOLOCATION;
    case Web::Permissions::PermissionName::Microphone:
        return LB_PERMISSION_MICROPHONE;
    case Web::Permissions::PermissionName::Notifications:
        return LB_PERMISSION_NOTIFICATIONS;
    }
    VERIFY_NOT_REACHED();
}

void View::send_permission_prompt(WebView::PermissionPromptRequest const& request, WebView::PermissionPromptCallback callback)
{
    auto id = m_next_permission_prompt_id++;
    m_permission_prompts.append({ .id = id, .request = request, .callback = move(callback) });

    // Name the requester in the same way as Ladybird's own prompt.
    ByteString requester;
    if (request.is_file)
        requester = "This file"sv;
    else if (request.top_level_origin.is_opaque())
        requester = "This page"sv;
    else if (auto port = request.top_level_origin.port(); port.has_value())
        requester = ByteString::formatted("{}:{}", request.top_level_origin.host().serialize(), *port);
    else
        requester = request.top_level_origin.host().serialize().to_byte_string();

    Vector<ByteString> labels;
    for (auto const& device : request.devices)
        labels.append(device.label.to_byte_string());
    Vector<LbPermissionDevice> devices;
    for (size_t index = 0; index < request.devices.size(); ++index) {
        auto const& device = request.devices[index];
        devices.append({
            .id = { device.id.characters(), device.id.length() },
            .label = { labels[index].characters(), labels[index].length() },
            .is_default = device.is_default,
        });
    }

    LbPermissionPrompt prompt {
        .request_id = id,
        .permission = lb_permission_of(request.name),
        .requester = { requester.characters(), requester.length() },
        .system_denied_notice = request.kind == WebView::PermissionPromptKind::SystemDeniedNotice,
        .show_os_hint = request.show_os_hint,
        .devices = devices.data(),
        .device_count = devices.size(),
    };
    auto const& callbacks = m_engine.callbacks();
    callbacks.permission_prompt(callbacks.context, m_tab_id, &prompt);
}

void View::permission_prompt_shown(u64 request_id)
{
    auto pending = m_permission_prompts.find_if([&](auto const& candidate) { return candidate.id == request_id; });
    if (pending != m_permission_prompts.end())
        did_show_permission_prompt(pending->request);
}

void View::answer_permission_prompt(u64 request_id, u32 outcome, ByteString const& device_id, bool open_system_settings)
{
    auto index = m_permission_prompts.find_first_index_if([&](auto const& candidate) { return candidate.id == request_id; });
    if (!index.has_value())
        return;
    auto pending = m_permission_prompts.take(*index);

    auto prompt_outcome = Web::Permissions::PromptOutcome::Dismissed;
    switch (outcome) {
    case LB_PERMISSION_ALLOW_ALWAYS:
        prompt_outcome = Web::Permissions::PromptOutcome::AllowAlways;
        break;
    case LB_PERMISSION_ALLOW_ONCE:
        prompt_outcome = Web::Permissions::PromptOutcome::AllowOnce;
        break;
    case LB_PERMISSION_BLOCK:
        prompt_outcome = Web::Permissions::PromptOutcome::Block;
        break;
    case LB_PERMISSION_IGNORED:
        prompt_outcome = Web::Permissions::PromptOutcome::Ignored;
        break;
    default:
        break;
    }
    bool allowed = prompt_outcome == Web::Permissions::PromptOutcome::AllowAlways || prompt_outcome == Web::Permissions::PromptOutcome::AllowOnce;
    // The answer uses the chosen device. So report the device before the answer.
    if (allowed && !device_id.is_empty())
        did_choose_permission_prompt_device(pending.request, device_id);
    if (open_system_settings) {
        if (auto device = WebView::capture_device_of(pending.request.name); device.has_value())
            WebView::Application::the().capture_authorizer().open_system_settings(*device);
    }
    pending.callback(prompt_outcome);
}

void View::install_dialog_hooks()
{
    on_request_alert = [this](Utf16String const& message) {
        send_dialog(LB_DIALOG_ALERT, message.to_byte_string(), {});
    };
    on_request_confirm = [this](Utf16String const& message) {
        send_dialog(LB_DIALOG_CONFIRM, message.to_byte_string(), {});
    };
    on_request_prompt = [this](Utf16String const& message, Utf16String const& default_text) {
        send_dialog(LB_DIALOG_PROMPT, message.to_byte_string(), default_text.to_byte_string());
    };
    on_request_before_unload = [this](String const&, Function<void(bool)> on_complete) {
        // The user already asked to close the tab, so do not ask the page for permission again.
        if (m_closing) {
            on_complete(true);
            return;
        }
        m_before_unload_callback = move(on_complete);
        send_dialog(LB_DIALOG_BEFORE_UNLOAD, {}, {});
    };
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
    request_close();
    // The tab must close also when the page does not answer.
    schedule_forced_close();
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

void View::did_request_discard()
{
    m_engine.discard_tab(*this);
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
    callbacks.url_changed(callbacks.context, m_tab_id, lb_string(serialized.bytes_as_string_view()), lb_string(address_text.bytes_as_string_view()));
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

void View::install_passkey_hooks()
{
    auto const& callbacks = m_engine.callbacks();

    on_request_passkey_choice = [this](WebView::PasskeyChoiceKind kind, String const& rp_id, Vector<Utf16String> const& options, WebView::PasskeyChoiceCallback on_choice) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_CHOICE);
        m_passkey_step->on_choice = move(on_choice);
        auto lb_kind = [&] {
            switch (kind) {
            case WebView::PasskeyChoiceKind::Account:
                return LB_PASSKEY_CHOICE_ACCOUNT;
            case WebView::PasskeyChoiceKind::AccountOrSecurityKey:
                return LB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY;
            case WebView::PasskeyChoiceKind::AccountForFormControl:
                return LB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL;
            case WebView::PasskeyChoiceKind::Authenticator:
                return LB_PASSKEY_CHOICE_AUTHENTICATOR;
            case WebView::PasskeyChoiceKind::OtherWaysToSignIn:
                return LB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN;
            case WebView::PasskeyChoiceKind::OtherWaysToCreate:
                return LB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE;
            case WebView::PasskeyChoiceKind::PasskeysNotRead:
                return LB_PASSKEY_CHOICE_PASSKEYS_NOT_READ;
            }
            VERIFY_NOT_REACHED();
        }();
        Vector<ByteString> option_strings;
        for (auto const& option : options)
            option_strings.append(option.to_byte_string());
        send_passkey_prompt(id, LB_PASSKEY_STEP_CHOICE, lb_kind, rp_id, option_strings);
    };

    on_request_security_key_prompt = [this](WebView::SecurityKeyPromptKind kind, String const& rp_id, ReadonlyBytes qr_code, Function<void()> on_cancel) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_SECURITY_KEY);
        m_passkey_step->on_cancel = move(on_cancel);
        auto lb_kind = kind == WebView::SecurityKeyPromptKind::SignIn ? LB_SECURITY_KEY_SIGN_IN : LB_SECURITY_KEY_CREATE_PASSKEY;
        send_passkey_prompt(id, LB_PASSKEY_STEP_SECURITY_KEY, lb_kind, rp_id, {}, qr_code);
    };

    on_update_phone_prompt = [this, &callbacks](WebView::PhonePromptState state) {
        auto lb_state = [&] {
            switch (state) {
            case WebView::PhonePromptState::ShowsQRCode:
                return LB_PHONE_SHOWS_QR_CODE;
            case WebView::PhonePromptState::BluetoothIsOff:
                return LB_PHONE_BLUETOOTH_IS_OFF;
            case WebView::PhonePromptState::BluetoothIsNotAllowed:
                return LB_PHONE_BLUETOOTH_IS_NOT_ALLOWED;
            case WebView::PhonePromptState::NoBluetooth:
                return LB_PHONE_NO_BLUETOOTH;
            case WebView::PhonePromptState::Connecting:
                return LB_PHONE_CONNECTING;
            case WebView::PhonePromptState::WaitingForUser:
                return LB_PHONE_WAITING_FOR_USER;
            }
            VERIFY_NOT_REACHED();
        }();
        callbacks.passkey_phone_state(callbacks.context, m_tab_id, lb_state);
    };

    on_request_pin = [this](WebView::PinPromptReason reason, String const& rp_id, Function<void(Optional<String>)> on_pin) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_PIN);
        m_passkey_step->on_pin = move(on_pin);
        auto lb_reason = [&] {
            switch (reason) {
            case WebView::PinPromptReason::SecurityKeyRequired:
                return LB_PIN_SECURITY_KEY_REQUIRED;
            case WebView::PinPromptReason::SecurityKeyWrong:
                return LB_PIN_SECURITY_KEY_WRONG;
            case WebView::PinPromptReason::NewBrowserPin:
                return LB_PIN_NEW_BROWSER_PIN;
            case WebView::PinPromptReason::BrowserPinRequired:
                return LB_PIN_BROWSER_PIN_REQUIRED;
            case WebView::PinPromptReason::BrowserPinWrong:
                return LB_PIN_BROWSER_PIN_WRONG;
            }
            VERIFY_NOT_REACHED();
        }();
        send_passkey_prompt(id, LB_PASSKEY_STEP_PIN, lb_reason, rp_id);
    };

    on_show_passkey_message = [this](WebView::PasskeyMessage message, String const& rp_id) {
        auto id = begin_passkey_step(LB_PASSKEY_STEP_MESSAGE);
        auto lb_message = [&] {
            switch (message) {
            case WebView::PasskeyMessage::SecurityKeyHasNoPasskey:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_HAS_NO_PASSKEY;
            case WebView::PasskeyMessage::SecurityKeyAlreadyHasPasskey:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY;
            case WebView::PasskeyMessage::SecurityKeyPinBlocked:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED;
            case WebView::PasskeyMessage::SecurityKeyNotSupported:
                return LB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED;
            case WebView::PasskeyMessage::PhoneHasNoPasskey:
                return LB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY;
            case WebView::PasskeyMessage::PhoneAlreadyHasPasskey:
                return LB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY;
            case WebView::PasskeyMessage::PhoneNotSupported:
                return LB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED;
            }
            VERIFY_NOT_REACHED();
        }();
        send_passkey_prompt(id, LB_PASSKEY_STEP_MESSAGE, lb_message, rp_id);
    };

    on_dismiss_passkey_prompt = [this, &callbacks] {
        // A message stays until the user closes it.
        if (!m_passkey_step.has_value() || m_passkey_step->step == LB_PASSKEY_STEP_MESSAGE)
            return;
        auto step = m_passkey_step.release_value();
        // Do not call on_cancel. The security key prompt calls it only when the user cancels the prompt, and the user
        // did not.
        if (step.on_choice)
            step.on_choice({});
        if (step.on_pin)
            step.on_pin({});
        callbacks.passkey_prompt_dismissed(callbacks.context, m_tab_id);
    };
}

u64 View::begin_passkey_step(LbPasskeyStep step)
{
    if (m_passkey_step.has_value()) {
        auto previous = m_passkey_step.release_value();
        if (previous.on_choice)
            previous.on_choice({});
        if (previous.on_pin)
            previous.on_pin({});
        if (previous.on_cancel)
            previous.on_cancel();
    }
    auto id = m_next_question_id++;
    m_passkey_step = PendingPasskeyStep { .id = id, .step = step, .on_choice = {}, .on_pin = {}, .on_cancel = {} };
    return id;
}

void View::send_passkey_prompt(u64 request_id, LbPasskeyStep step, u32 kind, String const& site, Vector<ByteString> const& options, ReadonlyBytes qr_code)
{
    auto site_string = site.to_byte_string();
    Vector<LbString> option_strings;
    for (auto const& option : options)
        option_strings.append({ option.characters(), option.length() });
    LbPasskeyPrompt prompt {
        .request_id = request_id,
        .step = static_cast<uint32_t>(step),
        .kind = kind,
        .site = { site_string.characters(), site_string.length() },
        .options = option_strings.data(),
        .option_count = option_strings.size(),
        .qr_code = qr_code.data(),
        .qr_code_length = qr_code.size(),
    };
    auto const& callbacks = m_engine.callbacks();
    callbacks.passkey_prompt(callbacks.context, m_tab_id, &prompt);
}

void View::answer_passkey_prompt(u64 request_id, bool answered, u32 choice, Optional<String> pin)
{
    if (!m_passkey_step.has_value() || m_passkey_step->id != request_id)
        return;
    // An answer can start the next step at once. So remove this step before its callback runs.
    auto step = m_passkey_step.release_value();
    switch (step.step) {
    case LB_PASSKEY_STEP_CHOICE:
        if (step.on_choice)
            step.on_choice(answered ? Optional<u32> { choice } : Optional<u32> {});
        break;
    case LB_PASSKEY_STEP_SECURITY_KEY:
        if (!answered && step.on_cancel)
            step.on_cancel();
        break;
    case LB_PASSKEY_STEP_PIN:
        if (step.on_pin)
            step.on_pin(answered ? move(pin) : Optional<String> {});
        break;
    case LB_PASSKEY_STEP_MESSAGE:
        break;
    }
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
            .kind = display.kind == ScreenCapture::SurfaceKind::Window ? LB_SHARED_DISPLAY_WINDOW : LB_SHARED_DISPLAY_SCREEN,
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

void View::content_settings_changed()
{
    HeadlessWebView::content_settings_changed();
    if (m_watches_site_settings)
        send_site_settings();
}

void View::autoplay_settings_changed()
{
    HeadlessWebView::autoplay_settings_changed();
    if (m_watches_site_settings)
        send_site_settings();
}

static LbPermissionDecision lb_decision_of(Optional<WebView::PermissionDecision> decision)
{
    if (!decision.has_value())
        return LB_PERMISSION_DECISION_ASK;
    switch (*decision) {
    case WebView::PermissionDecision::Allow:
        return LB_PERMISSION_DECISION_ALLOW;
    case WebView::PermissionDecision::AllowOnce:
        return LB_PERMISSION_DECISION_ALLOW_ONCE;
    case WebView::PermissionDecision::Block:
        return LB_PERMISSION_DECISION_BLOCK;
    }
    VERIFY_NOT_REACHED();
}

void View::watch_site_settings(bool watch)
{
    m_watches_site_settings = watch;
    if (watch)
        send_site_settings();
}

// Send the settings of the site that the page is from now. Ladybird's panel also reads them again for each change.
void View::send_site_settings()
{
    auto const& callbacks = m_engine.callbacks();
    auto origin = permission_origin();
    if (origin.is_opaque()) {
        LbSiteSettings settings {};
        callbacks.site_settings(callbacks.context, m_tab_id, &settings);
        return;
    }

    auto& app_settings = WebView::Application::settings();
    auto serialized_origin = origin.serialize();
    auto host = origin.host().serialize().to_byte_string();
    auto host_for_settings = current_host_for_settings();
    auto const& autoplay = app_settings.autoplay_settings();
    auto site_autoplay = autoplay.site_filters.get(serialized_origin);
    auto blocking = content_blocking_snapshot();

    Vector<ByteString> blocked_strings;
    blocked_strings.ensure_capacity(blocking.blocked_resources.size() * 2);
    for (auto const& resource : blocking.blocked_resources) {
        blocked_strings.append(resource.host.to_byte_string());
        blocked_strings.append(resource.kind.to_byte_string());
    }
    Vector<LbBlockedResource> blocked;
    for (size_t i = 0; i < blocked_strings.size(); i += 2) {
        blocked.append({
            .host = { blocked_strings[i].characters(), blocked_strings[i].length() },
            .kind = { blocked_strings[i + 1].characters(), blocked_strings[i + 1].length() },
        });
    }

    // Ladybird's panel shows no row for a permission that the user did not decide and the page did not ask for.
    Vector<LbSitePermission> permissions;
    bool has_decided_permissions = false;
    for (auto const& row : site_permission_rows()) {
        if (!row.decision.has_value() && !row.requested_by_page)
            continue;
        has_decided_permissions |= row.decision.has_value();
        permissions.append({
            .permission = static_cast<uint32_t>(lb_permission_of(row.name)),
            .decision = static_cast<uint32_t>(lb_decision_of(row.decision)),
            .one_time_grant_is_live = row.one_time_grant_is_live,
        });
    }

    auto has_force_dark_choice = is_private() == WebView::IsPrivate::Yes
        ? app_settings.has_private_force_dark_for_host(host_for_settings)
        : app_settings.content_settings().force_dark_per_host.contains(host_for_settings);

    LbSiteSettings settings {
        .has_site = true,
        .host = { host.characters(), host.length() },
        // A loopback host is potentially trustworthy also over plain HTTP. The location bar does the same.
        .insecure = origin.scheme() != "https"sv && !origin.host().is_loopback_or_localhost(),
        .autoplay = static_cast<uint32_t>(site_autoplay.value_or(autoplay.policy)),
        .default_autoplay = static_cast<uint32_t>(autoplay.policy),
        .autoplay_is_site_choice = site_autoplay.has_value(),
        .force_dark = force_dark_enabled(),
        .can_force_dark = can_set_force_dark(),
        .content_blocking = blocking.enabled(),
        .can_toggle_content_blocking = blocking.can_toggle(),
        .blocked_resources = blocked.data(),
        .blocked_resource_count = blocked.size(),
        .permissions = permissions.data(),
        .permission_count = permissions.size(),
        .can_reset = has_decided_permissions || site_autoplay.has_value() || has_force_dark_choice,
    };
    callbacks.site_settings(callbacks.context, m_tab_id, &settings);
}

void View::set_site_autoplay(Optional<Web::HTML::AutoplayPolicy> policy)
{
    auto origin = permission_origin();
    if (origin.is_opaque())
        return;
    auto& settings = WebView::Application::settings();
    if (policy.has_value())
        settings.add_autoplay_site_filter(origin.serialize(), *policy);
    else
        settings.remove_autoplay_site_filter(origin.serialize());
}

void View::set_site_force_dark(bool enabled)
{
    set_force_dark_enabled(enabled);
}

void View::set_site_content_blocking(bool enabled)
{
    auto snapshot = content_blocking_snapshot();
    if (!snapshot.site.has_value() || !snapshot.can_toggle())
        return;
    if (auto result = WebView::Application::settings().set_content_blocker_enabled_for_site(*snapshot.site, enabled); result.is_error()) {
        warnln("Lazybird: Unable to change content blocking for {}: {}", *snapshot.site, result.error());
        return;
    }
    reload();
}

void View::set_site_permission(Web::Permissions::PermissionName name, Optional<WebView::PermissionDecision> decision)
{
    auto origin = permission_origin();
    if (origin.is_opaque())
        return;
    ViewImplementation::set_site_permission(origin, name, decision);
    // Ladybird keeps permissions apart from the settings. The settings do not report a change to a permission.
    if (m_watches_site_settings)
        send_site_settings();
}

void View::reset_site_settings()
{
    auto origin = permission_origin();
    if (origin.is_opaque())
        return;
    auto& settings = WebView::Application::settings();
    auto host = current_host_for_settings();
    settings.remove_autoplay_site_filter(origin.serialize());
    if (is_private() == WebView::IsPrivate::Yes)
        settings.reset_private_force_dark_for_host(host);
    else
        settings.reset_host_setting(WebView::HostSetting::ForceDark, host);
    reset_site_permissions(origin);
    if (m_watches_site_settings)
        send_site_settings();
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
            .kind = kind,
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
    if (!full_page) {
        // Use the frame that the Compositor showed last. So the screenshot shows what the user sees, also when the page
        // changes.
        take_frame_snapshot([this, weak_this = make_weak_ptr<View>(), request_id](Optional<Gfx::ShareableBitmap> snapshot) {
            if (!weak_this)
                return;
            send_screenshot(request_id, snapshot.has_value() && snapshot->is_valid() ? snapshot->bitmap() : nullptr);
        });
        return;
    }

    m_pending_full_page_screenshot = request_id;
    page().async_take_document_screenshot(request_screenshot_of_page(), false);
}

void View::did_receive_screenshot(Badge<WebView::ViewImplementation>, Gfx::ShareableBitmap const& screenshot)
{
    // Ladybird's own screenshots also come here. Ladybird saves those itself.
    auto request_id = exchange(m_pending_full_page_screenshot, {});
    if (!request_id.has_value()) {
        ViewImplementation::did_receive_screenshot(Badge<View> {}, screenshot);
        return;
    }
    send_screenshot(*request_id, screenshot.is_valid() ? screenshot.bitmap() : nullptr);
}

void View::send_screenshot(u64 request_id, Gfx::Bitmap const* bitmap)
{
    auto const& callbacks = m_engine.callbacks();
    if (!bitmap || bitmap->width() <= 0 || bitmap->height() <= 0
        || (bitmap->format() != Gfx::BitmapFormat::BGRx8888 && bitmap->format() != Gfx::BitmapFormat::BGRA8888)) {
        callbacks.screenshot(callbacks.context, m_tab_id, request_id, 0, 0, 0, nullptr);
        return;
    }
    callbacks.screenshot(callbacks.context, m_tab_id, request_id, bitmap->width(), bitmap->height(), bitmap->pitch(), bitmap->scanline_u8(0));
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
