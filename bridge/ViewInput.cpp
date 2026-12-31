/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Utf8View.h>
#include <LibIPC/Limits.h>
#include <LibWebCommon/Page/DragEvent.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebView/ExtensionActions.h>
#include <LibWebView/Utilities.h>

#include "Engine.h"
#include "View.h"

#include <math.h>

namespace Lazybird {

using Web::UIEvents::KeyCode;
using Web::UIEvents::KeyModifier;

void View::handle_pinch_event(float x, float y, double scale_delta, u32 modifiers, bool continues_gesture)
{
    // The pinch zooms the visual viewport, as on a phone. It does not change the zoom level that ⌘= sets. A page that
    // zooms itself, such as a map, cancels the wheel event of the pinch. Then the viewport does not change.
    Web::PinchEvent event {};
    event.position = Gfx::IntPoint { static_cast<int>(roundf(x)), static_cast<int>(roundf(y)) }.to_type<Web::DevicePixels>();
    event.modifiers = static_cast<KeyModifier>(modifiers & KeyModifier::Mod_Mask);
    event.scale_delta = scale_delta;
    event.continues_gesture = continues_gesture;
    enqueue_input_event(move(event));
}

void View::handle_mouse_event(LbMouseEvent const& shell_event)
{
    Web::MouseEvent event {};
    switch (shell_event.type) {
    case LB_MOUSE_DOWN:
        event.type = Web::MouseEvent::Type::MouseDown;
        break;
    case LB_MOUSE_UP:
        event.type = Web::MouseEvent::Type::MouseUp;
        break;
    case LB_MOUSE_MOVE:
        event.type = Web::MouseEvent::Type::MouseMove;
        break;
    case LB_MOUSE_LEAVE:
        event.type = Web::MouseEvent::Type::MouseLeave;
        break;
    case LB_MOUSE_WHEEL:
        event.type = Web::MouseEvent::Type::MouseWheel;
        break;
    case LB_MOUSE_CANCEL:
        event.type = Web::MouseEvent::Type::MouseCancel;
        break;
    default:
        return;
    }

    auto position = Gfx::IntPoint { static_cast<int>(roundf(shell_event.x)), static_cast<int>(roundf(shell_event.y)) };
    m_last_mouse_position = position;
    event.position = position.to_type<Web::DevicePixels>();
    event.screen_position = event.position;
    event.button = static_cast<Web::UIEvents::MouseButton>(shell_event.button);
    event.buttons = static_cast<Web::UIEvents::MouseButton>(shell_event.buttons);
    event.modifiers = static_cast<KeyModifier>(shell_event.modifiers & KeyModifier::Mod_Mask);
    event.click_count = static_cast<int>(shell_event.click_count);
    if (event.type == Web::MouseEvent::Type::MouseUp)
        m_last_click_opens_background_tab = event.button == Web::UIEvents::MouseButton::Middle || event.modifiers == Web::UIEvents::Mod_PlatformCtrl;

    if (event.type == Web::MouseEvent::Type::MouseWheel) {
        auto precision = shell_event.wheel_is_precise ? Web::WheelDeltaPrecision::Precise : Web::WheelDeltaPrecision::Discrete;
        event.wheel_delta_x = shell_event.wheel_delta_x;
        event.wheel_delta_y = shell_event.wheel_delta_y;
        event.wheel_tick_120ths_x = Web::wheel_tick_120ths_from_pixel_delta(event.wheel_delta_x, precision);
        event.wheel_tick_120ths_y = Web::wheel_tick_120ths_from_pixel_delta(event.wheel_delta_y, precision);
        event.wheel_delta_precision = precision;
        if (shell_event.wheel_phase <= LB_WHEEL_PHASE_ENDED)
            event.scroll_gesture_phase = static_cast<Web::ScrollGesturePhase>(shell_event.wheel_phase);
        if (shell_event.gesture != 0)
            event.browser_data = make<ShellGestureData>(shell_event.gesture);
    }
    if (shell_event.has_locked_movement)
        event.locked_pointer_movement = Gfx::FloatPoint { shell_event.locked_movement_x, shell_event.locked_movement_y };

    enqueue_input_event(move(event));
}

void View::handle_drag_event(LbDragEventType type, float x, float y, u32 modifiers, Vector<ByteString> const& paths)
{
    // The page gets every file as an attachment of one message. A message with more of them ends the page's process.
    if (paths.size() > IPC::MAX_MESSAGE_FD_COUNT)
        return;

    Web::DragEvent event {};
    switch (type) {
    case LB_DRAG_ENTER:
        event.type = Web::DragEvent::Type::DragStart;
        break;
    case LB_DRAG_MOVE:
        event.type = Web::DragEvent::Type::DragMove;
        break;
    case LB_DRAG_LEAVE:
        event.type = Web::DragEvent::Type::DragEnd;
        enqueue_input_event(move(event));
        return;
    case LB_DRAG_DROP:
        event.type = Web::DragEvent::Type::Drop;
        break;
    default:
        return;
    }

    event.position = Gfx::IntPoint { static_cast<int>(roundf(x)), static_cast<int>(roundf(y)) }.to_type<Web::DevicePixels>();
    event.screen_position = event.position;
    event.button = Web::UIEvents::MouseButton::Primary;
    event.buttons = type == LB_DRAG_DROP ? Web::UIEvents::MouseButton::None : Web::UIEvents::MouseButton::Primary;
    event.modifiers = static_cast<KeyModifier>(modifiers & KeyModifier::Mod_Mask);
    for (auto const& path : paths) {
        if (auto file = WebView::create_selected_file(path); file.is_error())
            warnln("Lazybird: Unable to open {}: {}", path, file.error());
        else
            event.files.append(file.release_value());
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

// The character of a key without the modifiers. Ladybird's terminal view and Qt UI give the same characters.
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

void View::handle_key_event(LbKeyEvent const& shell_event)
{
    StringView key { shell_event.key, shell_event.key_length };
    StringView text { shell_event.text, shell_event.text_length };
    auto modifiers = static_cast<KeyModifier>(shell_event.modifiers & KeyModifier::Mod_Mask);
    auto has_shortcut_modifier = (modifiers & (KeyModifier::Mod_Ctrl | KeyModifier::Mod_Super)) != 0;
    m_last_click_opens_background_tab = false;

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
    event.type = shell_event.type == LB_KEY_UP ? Web::KeyEvent::Type::KeyUp : Web::KeyEvent::Type::KeyDown;
    event.key = key_code;
    event.unmodified_key = key_code;
    event.modifiers = modifiers;
    event.code_point = code_point;
    event.repeat = shell_event.repeat;
    event.should_insert_text = event.type == Web::KeyEvent::Type::KeyDown && types_text;
    enqueue_input_event(move(event));

    // A key can type more than one character, for example after a dead key. Commit that text as an input method does.
    if (shell_event.type == LB_KEY_DOWN && text_length > 1 && !has_shortcut_modifier)
        commit_text_from_input_method(Utf16String::from_utf8(text));
}

void View::handle_media_key(LbMediaKey key)
{
    if (m_engine.media_session_coordinator().now_playing_state().has_value())
        return;
    auto shortcut = [&] {
        switch (key) {
        case LB_MEDIA_KEY_PLAY_PAUSE:
            return "MediaPlayPause"sv;
        case LB_MEDIA_KEY_NEXT_TRACK:
            return "MediaNextTrack"sv;
        case LB_MEDIA_KEY_PREVIOUS_TRACK:
            return "MediaPrevTrack"sv;
        case LB_MEDIA_KEY_STOP:
            return "MediaStop"sv;
        }
        VERIFY_NOT_REACHED();
    }();
    (void)WebView::ExtensionActions::dispatch_command(*this, shortcut);
}

void View::handle_edit_command(LbEditCommand command)
{
    switch (command) {
    case LB_EDIT_CUT:
        cut_selection();
        break;
    case LB_EDIT_COPY:
        copy_selection();
        break;
    case LB_EDIT_PASTE:
        paste_from_clipboard(Web::Clipboard::PasteMode::AllMimeTypes);
        break;
    case LB_EDIT_SELECT_ALL:
        select_all();
        break;
    case LB_EDIT_UNDO:
        undo();
        break;
    case LB_EDIT_REDO:
        redo();
        break;
    }
}

}
