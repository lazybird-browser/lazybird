/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/Atomic.h>
#include <AK/ByteString.h>
#include <AK/Mutex.h>
#include <AK/Vector.h>
#include <LibCore/EventLoop.h>
#include <LibMain/Main.h>
#include <LibWebCommon/HTML/ColorPickerUpdateState.h>
#include <LibWebCommon/HTML/SelectedFile.h>
#include <LibWebView/URL.h>
#include <LibWebView/Utilities.h>

#include "Clipboard.h"
#include "Engine.h"
#include "SystemColors.h"
#include "View.h"
#include "zanybird_bridge.h"

#include <condition_variable>
#include <mutex>
#include <signal.h>

namespace {

Atomic<u64> s_next_tab_id { 1 };

// Other threads queue work for the engine through these. They are null while the engine does not run. Then
// run_on_engine() drops the work.
Mutex s_engine_lock;
Zanybird::Engine* s_engine { nullptr };
RefPtr<Core::WeakEventLoopReference> s_engine_event_loop;

template<typename Callback>
void run_on_engine(Callback&& callback)
{
    MutexLocker locker(s_engine_lock);
    if (!s_engine_event_loop)
        return;
    s_engine_event_loop->deferred_invoke([callback = forward<Callback>(callback)]() mutable {
        if (s_engine)
            callback(*s_engine);
    });
}

template<typename Callback>
void run_on_tab(ZbTabId tab_id, Callback&& callback)
{
    run_on_engine([tab_id, callback = forward<Callback>(callback)](Zanybird::Engine& engine) mutable {
        if (auto* view = engine.find_tab(tab_id))
            callback(*view);
    });
}

ByteString copy_string(char const* characters, size_t length)
{
    if (!characters || length == 0)
        return {};
    return ByteString { StringView { characters, length } };
}

Web::DevicePixelSize device_pixel_size(uint32_t width, uint32_t height)
{
    return Gfx::IntSize { max(1, static_cast<int>(width)), max(1, static_cast<int>(height)) }.to_type<Web::DevicePixels>();
}

}

namespace {

// A page host adds the token of a synchronized resize when it holds the frame or lets it go. The shell waits for the
// tokens on its own thread.
std::mutex s_resize_mutex;
std::condition_variable s_resize_condition;
HashTable<u64> s_held_resize_tokens;
HashTable<u64> s_committed_resize_tokens;
Atomic<u64> s_next_resize_token { 1 };

bool wait_for_resize_token(HashTable<u64>& tokens, u64 token, uint32_t timeout_ms)
{
    std::unique_lock lock(s_resize_mutex);
    auto arrived = s_resize_condition.wait_for(lock, std::chrono::milliseconds(timeout_ms), [&] { return tokens.contains(token); });
    tokens.remove(token);
    return arrived;
}

void signal_resize_token(HashTable<u64>& tokens, u64 token)
{
    {
        std::lock_guard lock(s_resize_mutex);
        tokens.set(token);
    }
    s_resize_condition.notify_all();
}

}

namespace Zanybird {

void synchronized_resize_frame_held(u64 token)
{
    signal_resize_token(s_held_resize_tokens, token);
}

void synchronized_resize_committed(u64 token)
{
    signal_resize_token(s_committed_resize_tokens, token);
}

}

extern "C" {

int zb_engine_run(ZbConfig const* config, ZbCallbacks const* callbacks)
{
    // A write to the socket of a helper process that exited fails with SIGPIPE. That signal must not stop this process.
    signal(SIGPIPE, SIG_IGN);

    auto report_failure = [&](StringView message) {
        callbacks->ready(callbacks->context, false, message.characters_without_null_termination(), message.length());
        return 1;
    };

    // The application keeps the arguments for its whole life. So the storage must live as long as the application.
    Vector<ByteString> argument_storage;
    argument_storage.append("zanybird"sv);
    argument_storage.append("--profile-path"sv);
    argument_storage.append(config->profile_directory);
    for (size_t i = 0; i < config->extra_argument_count; ++i)
        argument_storage.append(config->extra_arguments[i]);

    Vector<StringView> argument_views;
    Vector<char*> argv;
    for (auto const& argument : argument_storage) {
        argument_views.append(argument.view());
        argv.append(const_cast<char*>(argument.characters()));
    }
    argv.append(nullptr);

    Main::Arguments arguments {
        .argc = static_cast<int>(argument_storage.size()),
        .argv = argv.data(),
        .strings = argument_views.span(),
    };

    auto engine_or_error = Zanybird::Engine::create(arguments, ByteString { config->ladybird_app_directory }, *callbacks);
    if (engine_or_error.is_error()) {
        auto message = ByteString::formatted("{}", engine_or_error.error());
        return report_failure(message);
    }
    OwnPtr<Zanybird::Engine> engine = engine_or_error.release_value();

    // Another Zanybird owns the profile. It opened the URLs that this one got.
    if (engine->should_exit_after_profile_coordination())
        return report_failure("Zanybird is already running with this profile, which opened the pages instead."sv);

    {
        MutexLocker locker(s_engine_lock);
        s_engine = engine.ptr();
        s_engine_event_loop = Core::EventLoop::current_weak();
    }

    engine->did_start();
    callbacks->ready(callbacks->context, true, nullptr, 0);
    auto result = engine->execute();

    {
        MutexLocker locker(s_engine_lock);
        s_engine = nullptr;
        s_engine_event_loop = nullptr;
    }

    engine->close_all_tabs();
    engine = nullptr;

    if (result.is_error()) {
        warnln("Zanybird: The engine stopped: {}", result.error());
        return 1;
    }
    return result.value();
}

void zb_engine_quit(void)
{
    run_on_engine([](Zanybird::Engine& engine) {
        engine.save_tab_histories();
        Core::EventLoop::current().quit(0);
    });
}

ZbTabId zb_allocate_tab_id(void)
{
    return s_next_tab_id.fetch_add(1);
}

uint64_t zb_window_begin_synchronized_resize(ZbWindowId window, uint32_t pane)
{
    auto token = s_next_resize_token.fetch_add(1);
    run_on_engine([window, pane, token](Zanybird::Engine& engine) { engine.begin_synchronized_resize(window, static_cast<ZbPane>(pane), token); });
    return token;
}

bool zb_window_await_synchronized_resize_frame(ZbWindowId window, uint32_t pane, uint64_t token, uint32_t width, uint32_t height, uint32_t timeout_ms)
{
    run_on_engine([window, pane, token, size = Gfx::IntSize { static_cast<int>(width), static_cast<int>(height) }](Zanybird::Engine& engine) {
        engine.await_synchronized_resize_frame(window, static_cast<ZbPane>(pane), token, size);
    });
    return wait_for_resize_token(s_held_resize_tokens, token, timeout_ms);
}

void zb_window_commit_synchronized_resize(ZbWindowId window, uint32_t pane, uint64_t token, uint32_t timeout_ms)
{
    run_on_engine([window, pane, token](Zanybird::Engine& engine) { engine.commit_synchronized_resize(window, static_cast<ZbPane>(pane), token); });
    wait_for_resize_token(s_committed_resize_tokens, token, timeout_ms);
}

void zb_window_open(ZbWindowId window, bool is_private)
{
    run_on_engine([window, is_private](Zanybird::Engine& engine) {
        engine.open_window(window, is_private ? WebView::IsPrivate::Yes : WebView::IsPrivate::No);
    });
}

void zb_window_close(ZbWindowId window)
{
    run_on_engine([window](Zanybird::Engine& engine) { engine.close_window(window); });
}

void zb_window_set_focused(ZbWindowId window)
{
    run_on_engine([window](Zanybird::Engine& engine) { engine.set_focused_window(window); });
}

void zb_window_set_display(ZbWindowId window, bool has_display_id, uint64_t display_id, double refresh_rate)
{
    run_on_engine([window, display_id = has_display_id ? Optional<u64> { display_id } : Optional<u64> {}, refresh_rate](Zanybird::Engine& engine) {
        engine.set_window_display(window, display_id, refresh_rate);
    });
}

void zb_window_report(ZbWindowId window, ZbWindowReport const* report)
{
    Zanybird::ShellWindowReport copy {
        .is_focused = report->is_focused,
        .is_closing = report->is_closing,
        .state = report->state <= ZB_WINDOW_STATE_FULLSCREEN ? static_cast<WebView::WindowState>(report->state) : WebView::WindowState::Normal,
        .bounds = { report->x, report->y, report->width, report->height },
        .tabs = {},
        .current_index = {},
        .moved_tab = {},
    };
    copy.tabs.append(report->tabs, report->tab_count);
    if (report->has_current_tab && report->current_tab_index < report->tab_count)
        copy.current_index = report->current_tab_index;
    if (report->moved_tab != 0)
        copy.moved_tab = report->moved_tab;
    run_on_engine([window, report = move(copy)](Zanybird::Engine& engine) {
        engine.report_window(window, report);
    });
}

void zb_window_request_done(uint64_t request_id, char const* error, size_t error_length, ZbWindowId new_window)
{
    Optional<ByteString> error_string;
    if (error)
        error_string = copy_string(error, error_length);
    run_on_engine([request_id, error = move(error_string), new_window](Zanybird::Engine& engine) mutable {
        engine.window_request_done(request_id, move(error), new_window != 0 ? Optional<ZbWindowId> { new_window } : Optional<ZbWindowId> {});
    });
}

void zb_tab_create(ZbTabId tab_id, ZbWindowId window, char const* text, size_t text_length, uint32_t width, uint32_t height, double device_pixel_ratio, bool active)
{
    run_on_engine([tab_id, window, text = copy_string(text, text_length), size = device_pixel_size(width, height), device_pixel_ratio, active](Zanybird::Engine& engine) {
        engine.create_tab(tab_id, window, text, size, device_pixel_ratio, active);
    });
}

void zb_tab_move_to_window(ZbTabId tab_id, ZbWindowId window)
{
    run_on_engine([tab_id, window](Zanybird::Engine& engine) { engine.move_tab_to_window(tab_id, window); });
}

void zb_tab_close(ZbTabId tab_id, bool keep_history)
{
    run_on_engine([tab_id, keep_history](Zanybird::Engine& engine) {
        engine.close_tab(tab_id, keep_history ? Zanybird::ClosedTabHistory::Keep : Zanybird::ClosedTabHistory::Forget);
    });
}

void zb_tab_set_history_key(ZbTabId tab_id, uint64_t key)
{
    run_on_engine([tab_id, key](Zanybird::Engine& engine) {
        engine.set_tab_history_key(tab_id, key);
    });
}

void zb_engine_keep_tab_histories(uint64_t const* keys, size_t key_count)
{
    Vector<u64> kept;
    kept.append(keys, key_count);
    run_on_engine([kept = move(kept)](Zanybird::Engine& engine) {
        engine.keep_tab_histories(kept);
    });
}

void zb_tab_restore_closed_history(ZbTabId closed_tab, ZbTabId tab_id)
{
    run_on_engine([closed_tab, tab_id](Zanybird::Engine& engine) {
        engine.restore_closed_tab_history(closed_tab, tab_id);
    });
}

void zb_tab_forget_closed_history(ZbTabId tab_id)
{
    run_on_engine([tab_id](Zanybird::Engine& engine) {
        engine.forget_closed_tab_history(tab_id);
    });
}

void zb_tab_set_active(ZbTabId tab_id, bool active)
{
    run_on_engine([tab_id, active](Zanybird::Engine& engine) {
        engine.set_tab_active(tab_id, active);
    });
}

void zb_tab_set_pinned(ZbTabId tab_id, bool pinned)
{
    run_on_engine([tab_id, pinned](Zanybird::Engine& engine) {
        engine.set_tab_pinned(tab_id, pinned);
    });
}

void zb_tab_unload(ZbTabId tab_id)
{
    run_on_engine([tab_id](Zanybird::Engine& engine) {
        engine.unload_tab(tab_id);
    });
}

void zb_tab_click_extension_action(ZbTabId tab_id, char const* extension_id, size_t extension_id_length)
{
    run_on_engine([tab_id, extension_id = copy_string(extension_id, extension_id_length)](Zanybird::Engine& engine) {
        engine.click_extension_action(tab_id, extension_id);
    });
}

void zb_tab_open_extension_options(ZbTabId tab_id, char const* extension_id, size_t extension_id_length)
{
    run_on_engine([tab_id, extension_id = copy_string(extension_id, extension_id_length)](Zanybird::Engine& engine) {
        engine.open_extension_options(tab_id, extension_id);
    });
}

void zb_engine_set_extension_pinned(char const* extension_id, size_t extension_id_length, bool pinned)
{
    run_on_engine([extension_id = copy_string(extension_id, extension_id_length), pinned](Zanybird::Engine& engine) {
        engine.set_extension_pinned(extension_id, pinned);
    });
}

void zb_engine_extension_popup_shown(ZbTabId popup_tab)
{
    run_on_engine([popup_tab](Zanybird::Engine& engine) { engine.extension_popup_shown(popup_tab); });
}

void zb_engine_close_extension_popup(ZbTabId owner_tab)
{
    run_on_engine([owner_tab](Zanybird::Engine& engine) { engine.close_extension_popup_of(owner_tab); });
}

void zb_engine_send_extension_actions(void)
{
    run_on_engine([](Zanybird::Engine& engine) { engine.send_extension_actions(); });
}

void zb_tab_request_preview(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) { view.request_preview(); });
}

void zb_tab_take_screenshot(ZbTabId tab_id, uint64_t request_id, bool full_page)
{
    run_on_tab(tab_id, [request_id, full_page](Zanybird::View& view) { view.capture_screenshot(request_id, full_page); });
}

void zb_engine_set_split_tab(ZbWindowId window, ZbTabId tab_id)
{
    run_on_engine([window, tab_id](Zanybird::Engine& engine) {
        engine.set_split_tab(window, tab_id == 0 ? Optional<ZbTabId> {} : Optional<ZbTabId> { tab_id });
    });
}

void zb_tab_set_focused(ZbTabId tab_id, bool focused)
{
    run_on_tab(tab_id, [focused](Zanybird::View& view) {
        view.set_has_system_focus(focused);
    });
}

void zb_tab_resize(ZbTabId tab_id, uint32_t width, uint32_t height, double device_pixel_ratio)
{
    run_on_engine([tab_id, size = device_pixel_size(width, height), device_pixel_ratio](Zanybird::Engine& engine) {
        engine.set_last_viewport(size, device_pixel_ratio);
        if (auto* view = engine.find_tab(tab_id))
            view->resize(size, device_pixel_ratio);
    });
}

void zb_tab_load(ZbTabId tab_id, char const* text, size_t text_length, bool from_location_bar)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length), from_location_bar](Zanybird::View& view) {
        auto url = WebView::sanitize_url(text, WebView::Application::settings().search_engine_settings().engine);
        if (!url.has_value()) {
            warnln("Zanybird: Not a URL: {}", text);
            return;
        }
        if (from_location_bar)
            view.set_next_history_visit_transition(WebView::HistoryVisitTransition::Omnibox);
        view.load_from_browser_ui(*url);
    });
}

void zb_tab_go_back(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) {
        if (view.can_navigate_back())
            view.traverse_the_history_by_delta(-1);
    });
}

void zb_tab_go_forward(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) {
        if (view.can_navigate_forward())
            view.traverse_the_history_by_delta(1);
    });
}

void zb_tab_find(ZbTabId tab_id, char const* text, size_t text_length, bool case_sensitive)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length), case_sensitive](Zanybird::View& view) {
        view.find_in_page(Utf16String::from_utf8_with_replacement_character(text.view()), case_sensitive ? CaseSensitivity::CaseSensitive : CaseSensitivity::CaseInsensitive);
    });
}

void zb_tab_find_next(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) { view.find_in_page_next_match(); });
}

void zb_tab_find_previous(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) { view.find_in_page_previous_match(); });
}

void zb_tab_find_end(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) { view.find_in_page_end(); });
}

void zb_tab_evaluate(ZbTabId tab_id, uint64_t request_id, char const* script, size_t script_length)
{
    run_on_tab(tab_id, [request_id, script = copy_string(script, script_length)](Zanybird::View& view) {
        view.evaluate(request_id, script);
    });
}

void zb_tab_reload(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) {
        view.reload();
    });
}

void zb_tab_stop(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) {
        view.stop_loading();
    });
}

void zb_tab_view_source(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) { view.get_source(); });
}

void zb_engine_open_devtools(void)
{
    run_on_engine([](Zanybird::Engine& engine) { engine.open_devtools(); });
}

void zb_engine_close_devtools(void)
{
    run_on_engine([](Zanybird::Engine& engine) { engine.close_devtools(); });
}

void zb_tab_answer_passkey_prompt(ZbTabId tab_id, uint64_t request_id, bool answered, uint32_t choice, char const* pin, size_t pin_length)
{
    run_on_tab(tab_id, [request_id, answered, choice, has_pin = pin != nullptr, pin = copy_string(pin, pin_length)](Zanybird::View& view) {
        Optional<String> pin_string;
        if (answered && has_pin)
            pin_string = String::from_utf8_with_replacement_character(pin);
        view.answer_passkey_prompt(request_id, answered, choice, move(pin_string));
    });
}

void zb_tab_answer_external_url(ZbTabId tab_id, uint64_t request_id, bool accepted)
{
    run_on_tab(tab_id, [request_id, accepted](Zanybird::View& view) { view.answer_external_url(request_id, accepted); });
}

void zb_tab_answer_paste(ZbTabId tab_id, uint64_t request_id, bool accepted)
{
    run_on_tab(tab_id, [request_id, accepted](Zanybird::View& view) { view.answer_paste(request_id, accepted); });
}

void zb_tab_set_muted(ZbTabId tab_id, bool muted)
{
    run_on_tab(tab_id, [muted](Zanybird::View& view) { view.set_muted(muted); });
}

void zb_tab_watch_site_settings(ZbTabId tab_id, bool watch)
{
    run_on_tab(tab_id, [watch](Zanybird::View& view) { view.watch_site_settings(watch); });
}

void zb_tab_set_site_autoplay(ZbTabId tab_id, bool has_policy, uint32_t policy)
{
    if (has_policy && policy > ZB_AUTOPLAY_BLOCK)
        return;
    Optional<Web::HTML::AutoplayPolicy> autoplay;
    if (has_policy)
        autoplay = static_cast<Web::HTML::AutoplayPolicy>(policy);
    run_on_tab(tab_id, [autoplay](Zanybird::View& view) { view.set_site_autoplay(autoplay); });
}

void zb_tab_set_site_force_dark(ZbTabId tab_id, bool enabled)
{
    run_on_tab(tab_id, [enabled](Zanybird::View& view) { view.set_site_force_dark(enabled); });
}

void zb_tab_set_site_content_blocking(ZbTabId tab_id, bool enabled)
{
    run_on_tab(tab_id, [enabled](Zanybird::View& view) { view.set_site_content_blocking(enabled); });
}

void zb_tab_set_site_permission(ZbTabId tab_id, uint32_t permission, uint32_t decision)
{
    if (permission > ZB_PERMISSION_NOTIFICATIONS || decision > ZB_PERMISSION_DECISION_ASK)
        return;
    auto name = static_cast<Web::Permissions::PermissionName>(permission);
    Optional<WebView::PermissionDecision> choice;
    switch (decision) {
    case ZB_PERMISSION_DECISION_ALLOW:
        choice = WebView::PermissionDecision::Allow;
        break;
    case ZB_PERMISSION_DECISION_ALLOW_ONCE:
        choice = WebView::PermissionDecision::AllowOnce;
        break;
    case ZB_PERMISSION_DECISION_BLOCK:
        choice = WebView::PermissionDecision::Block;
        break;
    default:
        break;
    }
    run_on_tab(tab_id, [name, choice](Zanybird::View& view) { view.set_site_permission(name, choice); });
}

void zb_tab_reset_site_settings(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) { view.reset_site_settings(); });
}

void zb_tab_zoom(ZbTabId tab_id, uint32_t zoom)
{
    run_on_tab(tab_id, [zoom](Zanybird::View& view) {
        switch (zoom) {
        case ZB_ZOOM_IN:
            view.zoom_in();
            break;
        case ZB_ZOOM_OUT:
            view.zoom_out();
            break;
        case ZB_ZOOM_RESET:
            view.reset_zoom();
            break;
        default:
            break;
        }
    });
}

void zb_tab_edit(ZbTabId tab_id, uint32_t command)
{
    if (command > ZB_EDIT_REDO)
        return;
    run_on_tab(tab_id, [command](Zanybird::View& view) {
        view.handle_edit_command(static_cast<ZbEditCommand>(command));
    });
}

void zb_tab_pinch_event(ZbTabId tab_id, float x, float y, double scale_delta, uint32_t modifiers, bool continues_gesture)
{
    run_on_tab(tab_id, [x, y, scale_delta, modifiers, continues_gesture](Zanybird::View& view) {
        view.handle_pinch_event(x, y, scale_delta, modifiers, continues_gesture);
    });
}

void zb_tab_mouse_event(ZbTabId tab_id, ZbMouseEvent const* event)
{
    run_on_tab(tab_id, [copy = *event](Zanybird::View& view) {
        view.handle_mouse_event(copy);
    });
}

void zb_tab_key_event(ZbTabId tab_id, ZbKeyEvent const* event)
{
    run_on_tab(tab_id, [copy = *event, key = copy_string(event->key, event->key_length), text = copy_string(event->text, event->text_length)](Zanybird::View& view) mutable {
        // The strings of the event are valid only during the call that passed them. So the event points to the copies.
        copy.key = key.characters();
        copy.key_length = key.length();
        copy.text = text.characters();
        copy.text_length = text.length();
        view.handle_key_event(copy);
    });
}

void zb_tab_context_menu_action(ZbTabId tab_id, uint32_t action, uint32_t argument)
{
    if (action > ZB_CONTEXT_MENU_MEDIA_SET_PLAYBACK_RATE)
        return;
    run_on_tab(tab_id, [action, argument](Zanybird::View& view) {
        view.do_context_menu_action(static_cast<ZbContextMenuAction>(action), argument);
    });
}

void zb_tab_click_extension_menu_item(ZbTabId tab_id, uint64_t item_id, uint32_t modifiers)
{
    run_on_tab(tab_id, [item_id, modifiers](Zanybird::View& view) {
        view.click_extension_menu_item(item_id, modifiers);
    });
}

void zb_tab_select_dropdown_closed(ZbTabId tab_id, uint64_t request_id, bool has_item, uint32_t item_id)
{
    run_on_tab(tab_id, [request_id, item = has_item ? Optional<u32> { item_id } : Optional<u32> {}](Zanybird::View& view) {
        view.select_dropdown_closed(request_id, item);
    });
}

void zb_tab_set_marked_text(ZbTabId tab_id, char const* text, size_t text_length)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length)](Zanybird::View& view) {
        view.set_marked_text_from_input_method(Utf16String::from_utf8(text));
    });
}

void zb_tab_commit_text(ZbTabId tab_id, char const* text, size_t text_length)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length)](Zanybird::View& view) {
        view.commit_text_from_input_method(Utf16String::from_utf8(text));
    });
}

void zb_tab_unmark_text(ZbTabId tab_id)
{
    run_on_tab(tab_id, [](Zanybird::View& view) { view.unmark_text_from_input_method(); });
}

void zb_tab_permission_prompt_shown(ZbTabId tab_id, uint64_t request_id)
{
    run_on_tab(tab_id, [request_id](Zanybird::View& view) { view.permission_prompt_shown(request_id); });
}

void zb_tab_answer_permission_prompt(ZbTabId tab_id, uint64_t request_id, uint32_t outcome, char const* device_id, size_t device_id_length, bool open_system_settings)
{
    run_on_tab(tab_id, [request_id, outcome, device_id = copy_string(device_id, device_id_length), open_system_settings](Zanybird::View& view) {
        view.answer_permission_prompt(request_id, outcome, device_id, open_system_settings);
    });
}

void zb_tab_dialog_closed(ZbTabId tab_id, bool accepted, char const* text, size_t text_length)
{
    Optional<ByteString> response;
    if (text)
        response = ByteString { StringView { text, text_length } };
    run_on_tab(tab_id, [accepted, response = move(response)](Zanybird::View& view) mutable {
        view.dialog_closed(accepted, move(response));
    });
}

void zb_tab_file_picker_closed(ZbTabId tab_id, ZbString const* paths, size_t path_count)
{
    Vector<ByteString> file_paths;
    for (size_t i = 0; i < path_count; ++i)
        file_paths.append(copy_string(paths[i].characters, paths[i].length));
    run_on_tab(tab_id, [file_paths = move(file_paths)](Zanybird::View& view) {
        Vector<Web::HTML::SelectedFile> selected_files;
        for (auto const& path : file_paths) {
            if (auto file = WebView::create_selected_file(path); file.is_error())
                warnln("Zanybird: Unable to open {}: {}", path, file.error());
            else
                selected_files.append(file.release_value());
        }
        view.file_picker_closed(move(selected_files));
    });
}

void zb_tab_date_picker_closed(ZbTabId tab_id, bool has_value, char const* value, size_t value_length)
{
    Optional<Utf16String> picked;
    if (has_value)
        picked = Utf16String::from_utf8_with_replacement_character(StringView { value, value_length });
    run_on_tab(tab_id, [picked = move(picked)](Zanybird::View& view) mutable {
        view.date_picker_closed(move(picked));
    });
}

void zb_tab_color_picker_update(ZbTabId tab_id, bool has_color, uint32_t color, bool closed)
{
    Optional<Color> picked;
    if (has_color)
        picked = Color(color >> 24, (color >> 16) & 0xff, (color >> 8) & 0xff, color & 0xff);
    run_on_tab(tab_id, [picked, closed](Zanybird::View& view) {
        view.color_picker_update(picked, closed ? Web::HTML::ColorPickerUpdateState::Closed : Web::HTML::ColorPickerUpdateState::Update);
    });
}

void zb_engine_query_suggestions(uint64_t query_id, char const* text, size_t text_length)
{
    run_on_engine([query_id, text = copy_string(text, text_length)](Zanybird::Engine& engine) {
        engine.places().query_suggestions(query_id, String::from_utf8_with_replacement_character(text));
    });
}

void zb_engine_cancel_suggestions(void)
{
    run_on_engine([](Zanybird::Engine& engine) {
        engine.places().cancel_suggestions();
    });
}

void zb_engine_query_top_sites(uint64_t request_id, size_t limit)
{
    run_on_engine([request_id, limit](Zanybird::Engine& engine) {
        engine.places().send_top_sites(request_id, limit);
    });
}

void zb_engine_install_extension(char const* path, size_t path_length)
{
    run_on_engine([path = copy_string(path, path_length)](Zanybird::Engine& engine) {
        engine.begin_extension_install(path);
    });
}

void zb_engine_answer_extension_prompt(uint32_t kind, uint64_t request_id, bool accepted)
{
    run_on_engine([kind, request_id, accepted](Zanybird::Engine& engine) {
        if (kind == ZB_EXTENSION_PROMPT_INSTALL)
            engine.answer_extension_install(request_id, accepted);
        else
            engine.answer_extension_permission_prompt(request_id, accepted);
    });
}

void zb_engine_set_system_appearance(bool dark)
{
    auto colors = Zanybird::read_system_colors();
    run_on_engine([dark, colors](Zanybird::Engine& engine) {
        engine.set_system_appearance(dark, colors);
    });
}

void zb_engine_set_show_bookmarks_bar(uint32_t show)
{
    if (show > ZB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE)
        return;
    run_on_engine([show](Zanybird::Engine&) {
        auto& settings = WebView::Application::settings();
        auto appearance = settings.appearance();
        appearance.show_bookmarks_bar = static_cast<WebView::ShowBookmarksBar>(show);
        settings.set_appearance(appearance);
    });
}

void zb_engine_download_action(uint64_t id, uint32_t action)
{
    run_on_engine([id, action](Zanybird::Engine& engine) {
        auto& downloader = engine.file_downloader();
        switch (action) {
        case ZB_DOWNLOAD_PAUSE:
            downloader.pause_download(id);
            break;
        case ZB_DOWNLOAD_RESUME:
            downloader.resume_download(id);
            break;
        case ZB_DOWNLOAD_CANCEL:
            downloader.cancel_download(id);
            break;
        case ZB_DOWNLOAD_RETRY:
            downloader.retry_download(id);
            break;
        case ZB_DOWNLOAD_REMOVE:
            downloader.remove_inactive_download(id);
            break;
        default:
            break;
        }
    });
}

void zb_engine_send_downloads(void)
{
    run_on_engine([](Zanybird::Engine& engine) { engine.send_downloads(); });
}

void zb_engine_set_tab_settings(ZbTabSettings const* settings)
{
    run_on_engine([settings = *settings](Zanybird::Engine& engine) {
        engine.set_tab_settings(settings);
    });
}

uint32_t zb_system_accent_color(void)
{
    auto accent = Zanybird::read_system_colors().accent;
    return (static_cast<u32>(accent.red()) << 24) | (static_cast<u32>(accent.green()) << 16) | (static_cast<u32>(accent.blue()) << 8) | accent.alpha();
}

void zb_engine_clipboard_read(uint64_t request_id, char const* text, size_t text_length)
{
    ByteString clipboard_text;
    if (text)
        clipboard_text = ByteString { StringView { text, text_length } };
    run_on_engine([request_id, clipboard_text = move(clipboard_text)](Zanybird::Engine&) mutable {
        Zanybird::system_clipboard_was_read(request_id, move(clipboard_text));
    });
}

void zb_engine_save_path_chosen(uint64_t request_id, char const* path, size_t path_length)
{
    Optional<ByteString> chosen_path;
    if (path)
        chosen_path = ByteString { StringView { path, path_length } };
    run_on_engine([request_id, chosen_path = move(chosen_path)](Zanybird::Engine& engine) mutable {
        engine.save_path_chosen(request_id, move(chosen_path));
    });
}
}
