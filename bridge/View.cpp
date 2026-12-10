/*
 * Copyright (c) 2026, the Zedbird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Utf8View.h>
#include <LibCore/EventLoop.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/Cursor.h>
#include <LibGfx/SharedImageBuffer.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebView/PageBackingStores.h>

#include "Engine.h"
#include "View.h"

#include <math.h>

namespace Zedbird {

using Web::UIEvents::KeyCode;
using Web::UIEvents::KeyModifier;

ErrorOr<NonnullOwnPtr<View>> View::create(Engine& engine, ZbTabId tab_id, Web::DevicePixelSize viewport_size, double device_pixel_ratio, Optional<WebView::CanonicalTraversable&> traversable)
{
    auto view = adopt_own(*new View(engine, tab_id, viewport_size, device_pixel_ratio));
    // A tab starts hidden, and is shown once the shell makes it the active one.
    TRY(view->initialize_tab(Web::HTML::VisibilityState::Hidden, traversable));
    view->set_current_tab_of_window(false);
    // Without a remote layer the shell paints the frames itself, so the Compositor has to leave them where the CPU can
    // read them.
    view->set_presents_from_cpu_memory(!engine.shows_remote_layer());
    return view;
}

View::View(Engine& engine, ZbTabId tab_id, Web::DevicePixelSize initial_viewport_size, double device_pixel_ratio)
    : HeadlessWebView(engine.theme(), initial_viewport_size)
    , m_engine(engine)
    , m_tab_id(tab_id)
{
    m_device_pixel_ratio = device_pixel_ratio;

    auto const& callbacks = m_engine.callbacks();

    on_title_change = [this, &callbacks](Utf16String const& title) {
        auto utf8 = title.to_byte_string();
        callbacks.title_changed(callbacks.context, m_tab_id, utf8.characters(), utf8.length());
    };

    on_url_change = [this, &callbacks](URL::URL const& url) {
        auto serialized = url.serialize();
        auto bytes = serialized.bytes_as_string_view();
        callbacks.url_changed(callbacks.context, m_tab_id, bytes.characters_without_null_termination(), bytes.length());
        send_navigation_state();
    };

    on_loading_state_change = [this, &callbacks](bool is_loading) {
        callbacks.loading_changed(callbacks.context, m_tab_id, is_loading);
        send_navigation_state();
    };

    on_top_level_navigation_commit = [this] { send_navigation_state(); };
    on_browser_history_traversal_complete = [this] { send_navigation_state(); };

    on_favicon_change = [this, &callbacks](Optional<Gfx::Bitmap const&> favicon, Optional<URL::URL const&>) {
        if (!favicon.has_value() || favicon->format() != Gfx::BitmapFormat::BGRA8888) {
            callbacks.favicon_changed(callbacks.context, m_tab_id, 0, 0, 0, nullptr);
            return;
        }
        callbacks.favicon_changed(callbacks.context, m_tab_id, favicon->width(), favicon->height(), favicon->pitch(), favicon->scanline_u8(0));
    };

    on_cursor_change = [this, &callbacks](Gfx::Cursor const& cursor) {
        auto shell_cursor = cursor.visit(
            [](Gfx::StandardCursor standard_cursor) -> ZbCursor {
                switch (standard_cursor) {
                case Gfx::StandardCursor::Hidden:
                    return ZB_CURSOR_HIDDEN;
                case Gfx::StandardCursor::Crosshair:
                case Gfx::StandardCursor::Eyedropper:
                    return ZB_CURSOR_CROSSHAIR;
                case Gfx::StandardCursor::IBeam:
                    return ZB_CURSOR_IBEAM;
                case Gfx::StandardCursor::ResizeHorizontal:
                    return ZB_CURSOR_RESIZE_HORIZONTAL;
                case Gfx::StandardCursor::ResizeVertical:
                    return ZB_CURSOR_RESIZE_VERTICAL;
                case Gfx::StandardCursor::ResizeDiagonalTLBR:
                    return ZB_CURSOR_RESIZE_DIAGONAL_TLBR;
                case Gfx::StandardCursor::ResizeDiagonalBLTR:
                    return ZB_CURSOR_RESIZE_DIAGONAL_BLTR;
                case Gfx::StandardCursor::ResizeColumn:
                    return ZB_CURSOR_RESIZE_COLUMN;
                case Gfx::StandardCursor::ResizeRow:
                    return ZB_CURSOR_RESIZE_ROW;
                case Gfx::StandardCursor::Hand:
                case Gfx::StandardCursor::DragLink:
                    return ZB_CURSOR_HAND;
                case Gfx::StandardCursor::OpenHand:
                case Gfx::StandardCursor::Move:
                    return ZB_CURSOR_OPEN_HAND;
                case Gfx::StandardCursor::Drag:
                case Gfx::StandardCursor::DragCopy:
                    return ZB_CURSOR_CLOSED_HAND;
                case Gfx::StandardCursor::Disallowed:
                    return ZB_CURSOR_NOT_ALLOWED;
                case Gfx::StandardCursor::None:
                case Gfx::StandardCursor::Arrow:
                case Gfx::StandardCursor::Help:
                case Gfx::StandardCursor::Wait:
                case Gfx::StandardCursor::Progress:
                case Gfx::StandardCursor::ZoomIn:
                case Gfx::StandardCursor::ZoomOut:
                    return ZB_CURSOR_ARROW;
                }
                VERIFY_NOT_REACHED();
            },
            // FIXME: Show the page's own cursor images.
            [](Gfx::ImageCursor const&) { return ZB_CURSOR_ARROW; });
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

    // The page closed itself with window.close(), or finished closing after close() asked it to.
    on_close = [this] { m_engine.tab_did_close(*this); };

    // A page opened a window of its own, which gets a tab here.
    on_new_web_view = [this](Web::HTML::ActivateTab activate_tab, auto, WebView::CanonicalTraversable& traversable) -> String {
        auto view = View::create(m_engine, zb_allocate_tab_id(), viewport_size(), m_device_pixel_ratio, traversable);
        if (view.is_error()) {
            dbgln("Zedbird: Unable to open a tab for a new window: {}", view.error());
            return {};
        }
        return m_engine.adopt_tab(view.release_value(), m_tab_id, activate_tab == Web::HTML::ActivateTab::Yes).handle();
    };

    // The size of a tab is the size the shell gives its page, whatever the page asks for.
    on_resize_window = [](auto) { };
    on_reposition_window = [](auto) { };
    on_maximize_window = [] { };
    on_restore_window = [] { };
    on_minimize_window = [] { };
    on_fullscreen_window = [this] { set_is_fullscreen(Web::ViewportIsFullscreen::Yes); };
    on_exit_fullscreen_window = [this] { set_is_fullscreen(Web::ViewportIsFullscreen::No); };

    // FIXME: Show these in the shell. Until then, a page that asks is answered at once, as if the user dismissed them.
    on_request_before_unload = [](auto const&, Function<void(bool)> on_complete) { on_complete(true); };
    on_request_alert = [this](auto const&) {
        Core::deferred_invoke([weak_this = make_weak_ptr<View>()] {
            if (weak_this)
                weak_this->alert_closed();
        });
    };
    on_request_confirm = [this](auto const&) {
        Core::deferred_invoke([weak_this = make_weak_ptr<View>()] {
            if (weak_this)
                weak_this->confirm_closed(false);
        });
    };
    on_request_prompt = [this](auto const&, auto const&) {
        Core::deferred_invoke([weak_this = make_weak_ptr<View>()] {
            if (weak_this)
                weak_this->prompt_closed({});
        });
    };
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
        // The shell drops the frames of the tabs it does not show, so it needs this tab's frame again.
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
    // A page that does not answer is closed anyway.
    schedule_forced_close();
}

void View::did_accept_presented_backing_store(i32, Gfx::IntRect)
{
    send_frame();
}

void View::did_present_frame_in_remote_layer(Gfx::IntSize size, double device_pixel_ratio)
{
    if (exchange(m_has_presented_in_remote_layer, true))
        return;
    dbgln("Zedbird: Tab {} presents {}x{} frames at {}x in the remote layer", m_tab_id, size.width(), size.height(), device_pixel_ratio);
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
        dbgln("Zedbird: Frames in {} are not supported", Gfx::bitmap_format_name(bitmap->format()));
        return;
    }

    // A page's frames are opaque, whatever their format says, as the page paints its canvas color under them.
    auto const& callbacks = m_engine.callbacks();
    callbacks.frame(callbacks.context, m_tab_id, width, height, bitmap->pitch(), bitmap->scanline_u8(0), true, frame->device_pixel_ratio);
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

WebView::ViewImplementation* View::create_view_for_new_tab_or_window(WebView::IsPrivate)
{
    auto view = View::create(m_engine, zb_allocate_tab_id(), viewport_size(), m_device_pixel_ratio);
    if (view.is_error()) {
        dbgln("Zedbird: Unable to open a tab: {}", view.error());
        return nullptr;
    }
    return &m_engine.adopt_tab(view.release_value(), m_tab_id, true);
}

void View::handle_mouse_event(ZbMouseEvent const& shell_event)
{
    Web::MouseEvent event {};
    switch (shell_event.type) {
    case ZB_MOUSE_DOWN:
        event.type = Web::MouseEvent::Type::MouseDown;
        break;
    case ZB_MOUSE_UP:
        event.type = Web::MouseEvent::Type::MouseUp;
        break;
    case ZB_MOUSE_MOVE:
        event.type = Web::MouseEvent::Type::MouseMove;
        break;
    case ZB_MOUSE_LEAVE:
        event.type = Web::MouseEvent::Type::MouseLeave;
        break;
    case ZB_MOUSE_WHEEL:
        event.type = Web::MouseEvent::Type::MouseWheel;
        break;
    default:
        return;
    }

    auto position = Gfx::IntPoint { static_cast<int>(roundf(shell_event.x)), static_cast<int>(roundf(shell_event.y)) };
    event.position = position.to_type<Web::DevicePixels>();
    event.screen_position = event.position;
    event.button = static_cast<Web::UIEvents::MouseButton>(shell_event.button);
    event.buttons = static_cast<Web::UIEvents::MouseButton>(shell_event.buttons);
    event.modifiers = static_cast<KeyModifier>(shell_event.modifiers & KeyModifier::Mod_Mask);
    event.click_count = static_cast<int>(shell_event.click_count);

    if (event.type == Web::MouseEvent::Type::MouseWheel) {
        auto precision = shell_event.wheel_is_precise ? Web::WheelDeltaPrecision::Precise : Web::WheelDeltaPrecision::Discrete;
        event.wheel_delta_x = shell_event.wheel_delta_x;
        event.wheel_delta_y = shell_event.wheel_delta_y;
        event.wheel_tick_120ths_x = Web::wheel_tick_120ths_from_pixel_delta(event.wheel_delta_x, precision);
        event.wheel_tick_120ths_y = Web::wheel_tick_120ths_from_pixel_delta(event.wheel_delta_y, precision);
        event.wheel_delta_precision = precision;
    }

    enqueue_input_event(move(event));
}

static KeyCode key_code_for_named_key(StringView key)
{
    static constexpr struct {
        StringView name;
        KeyCode key_code;
    } named_keys[] = {
        { "enter"sv, KeyCode::Key_Return },
        { "tab"sv, KeyCode::Key_Tab },
        { "backspace"sv, KeyCode::Key_Backspace },
        { "escape"sv, KeyCode::Key_Escape },
        { "space"sv, KeyCode::Key_Space },
        { "delete"sv, KeyCode::Key_Delete },
        { "insert"sv, KeyCode::Key_Insert },
        { "left"sv, KeyCode::Key_Left },
        { "right"sv, KeyCode::Key_Right },
        { "up"sv, KeyCode::Key_Up },
        { "down"sv, KeyCode::Key_Down },
        { "home"sv, KeyCode::Key_Home },
        { "end"sv, KeyCode::Key_End },
        { "pageup"sv, KeyCode::Key_PageUp },
        { "pagedown"sv, KeyCode::Key_PageDown },
        { "f1"sv, KeyCode::Key_F1 },
        { "f2"sv, KeyCode::Key_F2 },
        { "f3"sv, KeyCode::Key_F3 },
        { "f4"sv, KeyCode::Key_F4 },
        { "f5"sv, KeyCode::Key_F5 },
        { "f6"sv, KeyCode::Key_F6 },
        { "f7"sv, KeyCode::Key_F7 },
        { "f8"sv, KeyCode::Key_F8 },
        { "f9"sv, KeyCode::Key_F9 },
        { "f10"sv, KeyCode::Key_F10 },
        { "f11"sv, KeyCode::Key_F11 },
        { "f12"sv, KeyCode::Key_F12 },
    };
    for (auto const& named_key : named_keys) {
        if (named_key.name == key)
            return named_key.key_code;
    }
    return KeyCode::Key_Invalid;
}

// The character that a key carries without the modifiers, as the terminal view and the Qt UI give it.
static u32 code_point_for_named_key(KeyCode key_code)
{
    switch (key_code) {
    case KeyCode::Key_Return:
        return '\n';
    case KeyCode::Key_Tab:
        return '\t';
    case KeyCode::Key_Backspace:
        return '\b';
    case KeyCode::Key_Escape:
        return 0x1b;
    case KeyCode::Key_Space:
        return ' ';
    default:
        return 0;
    }
}

static bool is_typed_character(u32 code_point)
{
    return code_point >= ' ' && code_point != 0x7f;
}

void View::handle_key_event(ZbKeyEvent const& shell_event)
{
    StringView key { shell_event.key, shell_event.key_length };
    StringView text { shell_event.text, shell_event.text_length };
    auto modifiers = static_cast<KeyModifier>(shell_event.modifiers & KeyModifier::Mod_Mask);
    auto has_shortcut_modifier = (modifiers & (KeyModifier::Mod_Ctrl | KeyModifier::Mod_Super)) != 0;

    Utf8View key_view { key };
    Utf8View text_view { text };
    auto key_is_one_character = key_view.validate() && key_view.length() == 1;
    auto text_length = text_view.validate() ? text_view.length() : 0;

    auto key_code = KeyCode::Key_Invalid;
    u32 code_point = 0;
    if (key_is_one_character) {
        code_point = *key_view.begin();
        key_code = Web::UIEvents::code_point_to_key_code(code_point);
    } else {
        key_code = key_code_for_named_key(key);
        code_point = code_point_for_named_key(key_code);
    }
    if (text_length == 1 && is_typed_character(*text_view.begin()))
        code_point = *text_view.begin();
    if (key_code == KeyCode::Key_Invalid && code_point == 0)
        return;

    auto types_text = text_length == 1 && is_typed_character(code_point) && !has_shortcut_modifier;

    Web::KeyEvent event {};
    event.type = shell_event.type == ZB_KEY_UP ? Web::KeyEvent::Type::KeyUp : Web::KeyEvent::Type::KeyDown;
    event.key = key_code;
    event.unmodified_key = key_code;
    event.modifiers = modifiers;
    event.code_point = code_point;
    event.repeat = shell_event.repeat;
    event.should_insert_text = event.type == Web::KeyEvent::Type::KeyDown && types_text;
    enqueue_input_event(move(event));

    // Text that takes more than one character to type, as from a dead key, goes in as an input method would put it.
    if (shell_event.type == ZB_KEY_DOWN && text_length > 1 && !has_shortcut_modifier)
        commit_text_from_input_method(Utf16String::from_utf8(text));
}

void View::handle_edit_command(ZbEditCommand command)
{
    switch (command) {
    case ZB_EDIT_CUT:
        cut_selection();
        break;
    case ZB_EDIT_COPY:
        copy_selection();
        break;
    case ZB_EDIT_PASTE:
        paste_from_clipboard(Web::Clipboard::PasteMode::AllMimeTypes);
        break;
    case ZB_EDIT_SELECT_ALL:
        select_all();
        break;
    case ZB_EDIT_UNDO:
        undo();
        break;
    case ZB_EDIT_REDO:
        redo();
        break;
    }
}

}
