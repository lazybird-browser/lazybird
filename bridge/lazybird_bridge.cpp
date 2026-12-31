/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/Atomic.h>
#include <AK/ByteString.h>
#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/JsonValue.h>
#include <AK/Mutex.h>
#include <AK/ScopeGuard.h>
#include <AK/Vector.h>
#include <LibCore/EventLoop.h>
#include <LibCore/Platform/ThreadQoS.h>
#include <LibCore/System.h>
#include <LibMain/Main.h>
#include <LibWebCommon/HTML/ColorPickerUpdateState.h>
#include <LibWebCommon/HTML/SelectedFile.h>
#include <LibWebView/BuildInformation.h>
#include <LibWebView/ExtensionOmnibox.h>
#include <LibWebView/NoOpNotificationBackend.h>
#include <LibWebView/NotificationManager.h>
#include <LibWebView/URL.h>
#include <LibWebView/Utilities.h>
#include <LibWebView/WebUI/ApplicationWebUI.h>

#include "Clipboard.h"
#include "Engine.h"
#include "LbString.h"
#include "SystemColors.h"
#include "View.h"
#include "lazybird_bridge.h"

#include <condition_variable>
#include <memory>
#include <mutex>
#include <signal.h>
#include <string.h>
#if defined(AK_OS_WINDOWS)
#    include <AK/Windows.h>
#    include <objbase.h>
#else
#    include <sys/resource.h>
#endif

namespace {

Atomic<u64> s_next_tab_id { 1 };

// Other threads queue work for the engine through these. They are null while the engine does not run. Then
// run_on_engine() drops the work.
Mutex s_engine_lock;
Lazybird::Engine* s_engine { nullptr };
RefPtr<Core::WeakEventLoopReference> s_engine_event_loop;

// Returns false when the engine does not run, and so drops the work.
template<typename Callback>
bool run_on_engine(Callback&& callback)
{
    MutexLocker locker(s_engine_lock);
    if (!s_engine_event_loop)
        return false;
    s_engine_event_loop->deferred_invoke([callback = forward<Callback>(callback)]() mutable {
        if (s_engine)
            callback(*s_engine);
    });
    return true;
}

// Returns none when the engine does not run, or does not answer in time.
template<typename T, typename Callback>
Optional<T> ask_engine(uint32_t timeout_ms, Callback&& callback)
{
    // The engine may answer after the shell stopped waiting. So the answer lives as long as either of them uses it.
    struct Answer {
        std::mutex mutex;
        std::condition_variable condition;
        Optional<T> value;
    };
    auto answer = std::make_shared<Answer>();
    auto queued = run_on_engine([answer, callback = forward<Callback>(callback)](Lazybird::Engine& engine) {
        auto value = callback(engine);
        std::lock_guard lock(answer->mutex);
        answer->value = value;
        answer->condition.notify_one();
    });
    if (!queued)
        return {};
    std::unique_lock lock(answer->mutex);
    answer->condition.wait_for(lock, std::chrono::milliseconds(timeout_ms), [&] { return answer->value.has_value(); });
    return answer->value;
}

template<typename Callback>
void run_on_tab(LbTabId tab_id, Callback&& callback)
{
    run_on_engine([tab_id, callback = forward<Callback>(callback)](Lazybird::Engine& engine) mutable {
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

// Ladybird's bookmarks have no ID where the bookmarks bar is meant, and no title where the user gave none.
Optional<String> copy_id(char const* characters, size_t length)
{
    if (!characters || length == 0)
        return {};
    return String::from_utf8_with_replacement_character({ characters, length });
}

Optional<String> copy_title(char const* characters, size_t length)
{
    return copy_id(characters, length);
}

Optional<URL::URL> parse_bookmark_url(Lazybird::Engine& engine, ByteString const& text)
{
    auto url = WebView::sanitize_url(text);
    if (!url.has_value())
        engine.callbacks().notice(engine.callbacks().context, {}, Lazybird::lb_string("This bookmark needs a valid URL"sv));
    return url;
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

namespace Lazybird {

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

int lb_engine_run(LbConfig const* config, LbCallbacks const* callbacks)
{
#if defined(AK_OS_WINDOWS)
    // Ladybird does this in its own main(), which Lazybird does not run. Without it, the engine has no sockets.
    windows_init();
    ScopeGuard shut_windows_down = [] { windows_shutdown(); };

    // The notifications and the default browser use COM on this thread, whose event loop handles no window messages.
    auto com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    ScopeGuard uninitialize_com = [&] {
        if (SUCCEEDED(com))
            CoUninitialize();
    };
#else
    // A write to the socket of a helper process that exited fails with SIGPIPE. That signal must not stop this process.
    signal(SIGPIPE, SIG_IGN);

    // Ladybird raises this in its own main(), which Lazybird does not run. An app on macOS starts with a limit of 256,
    // and a tab closes when its page crashes and no file is left to launch another process with.
    if (auto result = Core::System::set_resource_limits(RLIMIT_NOFILE, 65536); result.is_error())
        warnln("Lazybird: Unable to raise the limit of open files: {}", result.error());
#endif

    // The main thread waits for this one while a window resizes, and each frame passes through it.
    if (auto result = Core::Platform::set_current_thread_qos(Core::Platform::ThreadQoS::UserInteractive); result.is_error())
        warnln("Lazybird: Unable to raise the priority of the engine's thread: {}", result.error());

    auto report_failure = [&](StringView message) {
        callbacks->ready(callbacks->context, false, message.characters_without_null_termination(), message.length());
        return 1;
    };

    // The application keeps the arguments for its whole life. So the storage must live as long as the application.
    Vector<ByteString> argument_storage;
    argument_storage.append("lazybird"sv);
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

    Vector<String> browser_shortcuts;
    for (size_t i = 0; i < config->browser_shortcut_count; ++i)
        browser_shortcuts.append(String::from_utf8_without_validation(StringView { config->browser_shortcuts[i], strlen(config->browser_shortcuts[i]) }.bytes()));

    auto engine_or_error = Lazybird::Engine::create(arguments, ByteString { config->ladybird_app_directory }, move(browser_shortcuts), *callbacks);
    if (engine_or_error.is_error()) {
        auto message = ByteString::formatted("{}", engine_or_error.error());
        return report_failure(message);
    }
    OwnPtr<Lazybird::Engine> engine = engine_or_error.release_value();

    // Another Lazybird owns the profile. It opened the URLs that this one got.
    if (engine->should_exit_after_profile_coordination())
        return report_failure("Lazybird is already running with this profile, which opened the pages instead."sv);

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
#if defined(AK_OS_WINDOWS)
    // Ladybird never destroys the backend itself, which takes down its notifications.
    WebView::NotificationManager::the().set_backend(make<WebView::NoOpNotificationBackend>());
#endif
    engine = nullptr;

    if (result.is_error()) {
        warnln("Lazybird: The engine stopped: {}", result.error());
        return 1;
    }
    return result.value();
}

bool lb_engine_quit(void)
{
    return run_on_engine([](Lazybird::Engine& engine) {
        engine.save_tab_histories();
        Core::EventLoop::current().quit(0);
    });
}

LbTabId lb_allocate_tab_id(void)
{
    return s_next_tab_id.fetch_add(1);
}

uint64_t lb_window_begin_synchronized_resize(LbWindowId window, uint32_t pane)
{
    auto token = s_next_resize_token.fetch_add(1);
    run_on_engine([window, pane, token](Lazybird::Engine& engine) { engine.begin_synchronized_resize(window, static_cast<LbPane>(pane), token); });
    return token;
}

bool lb_window_await_synchronized_resize_frame(LbWindowId window, uint32_t pane, uint64_t token, uint32_t width, uint32_t height, uint32_t timeout_ms)
{
    run_on_engine([window, pane, token, size = Gfx::IntSize { static_cast<int>(width), static_cast<int>(height) }](Lazybird::Engine& engine) {
        engine.await_synchronized_resize_frame(window, static_cast<LbPane>(pane), token, size);
    });
    return wait_for_resize_token(s_held_resize_tokens, token, timeout_ms);
}

void lb_window_commit_synchronized_resize(LbWindowId window, uint32_t pane, uint64_t token, uint32_t timeout_ms)
{
    run_on_engine([window, pane, token](Lazybird::Engine& engine) { engine.commit_synchronized_resize(window, static_cast<LbPane>(pane), token); });
    wait_for_resize_token(s_committed_resize_tokens, token, timeout_ms);
}

void lb_window_open(LbWindowId window, bool is_private)
{
    run_on_engine([window, is_private](Lazybird::Engine& engine) {
        engine.open_window(window, is_private ? WebView::IsPrivate::Yes : WebView::IsPrivate::No);
    });
}

void lb_window_close(LbWindowId window)
{
    run_on_engine([window](Lazybird::Engine& engine) { engine.close_window(window); });
}

void lb_window_restore_closed(LbWindowId closed_window, LbWindowId window)
{
    run_on_engine([closed_window, window](Lazybird::Engine&) { WebView::ExtensionPlaces::release_session_values(closed_window, true, window); });
}

void lb_window_forget_closed(LbWindowId closed_window)
{
    run_on_engine([closed_window](Lazybird::Engine&) { WebView::ExtensionPlaces::release_session_values(closed_window, true, {}); });
}

void lb_window_set_focused(LbWindowId window)
{
    run_on_engine([window](Lazybird::Engine& engine) { engine.set_focused_window(window); });
}

void lb_window_set_display(LbWindowId window, bool has_display_id, uint64_t display_id, double refresh_rate, uint32_t screen_width, uint32_t screen_height)
{
    auto screen_size = Gfx::IntSize { static_cast<int>(screen_width), static_cast<int>(screen_height) };
    run_on_engine([window, display_id = has_display_id ? Optional<u64> { display_id } : Optional<u64> {}, refresh_rate, screen_size](Lazybird::Engine& engine) {
        engine.set_window_display(window, display_id, refresh_rate, screen_size);
    });
}

void lb_window_report(LbWindowId window, LbWindowReport const* report)
{
    Lazybird::ShellWindowReport copy {
        .is_focused = report->is_focused,
        .is_closing = report->is_closing,
        .state = report->state <= LB_WINDOW_STATE_FULLSCREEN ? static_cast<WebView::WindowState>(report->state) : WebView::WindowState::Normal,
        .bounds = { report->x, report->y, report->width, report->height },
        .tabs = {},
        .current_index = {},
        .moved_tab = {},
        .title_preface = String::from_utf8_with_replacement_character({ report->title_preface.characters, report->title_preface.length }),
    };
    copy.tabs.append(report->tabs, report->tab_count);
    if (report->has_current_tab && report->current_tab_index < report->tab_count)
        copy.current_index = report->current_tab_index;
    if (report->moved_tab != 0)
        copy.moved_tab = report->moved_tab;
    run_on_engine([window, report = move(copy)](Lazybird::Engine& engine) {
        engine.report_window(window, report);
    });
}

void lb_window_request_done(uint64_t request_id, char const* error, size_t error_length, LbWindowId new_window)
{
    Optional<ByteString> error_string;
    if (error)
        error_string = copy_string(error, error_length);
    run_on_engine([request_id, error = move(error_string), new_window](Lazybird::Engine& engine) mutable {
        engine.window_request_done(request_id, move(error), new_window != 0 ? Optional<LbWindowId> { new_window } : Optional<LbWindowId> {});
    });
}

void lb_tab_create(LbTabId tab_id, LbWindowId window, char const* text, size_t text_length, uint32_t destination_kind, uint32_t width, uint32_t height, double device_pixel_ratio, bool active)
{
    run_on_engine([tab_id, window, text = copy_string(text, text_length), destination_kind, size = device_pixel_size(width, height), device_pixel_ratio, active](Lazybird::Engine& engine) {
        engine.create_tab(tab_id, window, text, destination_kind, size, device_pixel_ratio, active);
    });
}

void lb_tab_move_to_window(LbTabId tab_id, LbWindowId window)
{
    run_on_engine([tab_id, window](Lazybird::Engine& engine) { engine.move_tab_to_window(tab_id, window); });
}

void lb_tab_allow_scripts_to_close(LbTabId tab_id)
{
    run_on_engine([tab_id](Lazybird::Engine& engine) { engine.allow_scripts_to_close_tab(tab_id); });
}

void lb_tab_close(LbTabId tab_id, bool keep_history)
{
    run_on_engine([tab_id, keep_history](Lazybird::Engine& engine) {
        engine.close_tab(tab_id, keep_history ? Lazybird::ClosedTabHistory::Keep : Lazybird::ClosedTabHistory::Forget);
    });
}

void lb_tab_set_history_key(LbTabId tab_id, uint64_t key)
{
    run_on_engine([tab_id, key](Lazybird::Engine& engine) {
        engine.set_tab_history_key(tab_id, key);
    });
}

void lb_engine_keep_tab_histories(uint64_t const* keys, size_t key_count)
{
    Vector<u64> kept;
    kept.append(keys, key_count);
    run_on_engine([kept = move(kept)](Lazybird::Engine& engine) {
        engine.keep_tab_histories(kept);
    });
}

void lb_tab_copy(LbTabId source, LbTabId tab_id)
{
    run_on_engine([source, tab_id](Lazybird::Engine& engine) { engine.copy_tab(source, tab_id); });
}

void lb_tab_restore_closed_history(LbTabId closed_tab, LbTabId tab_id)
{
    run_on_engine([closed_tab, tab_id](Lazybird::Engine& engine) {
        engine.restore_closed_tab_history(closed_tab, tab_id);
    });
}

void lb_tab_forget_closed_history(LbTabId tab_id)
{
    run_on_engine([tab_id](Lazybird::Engine& engine) {
        engine.forget_closed_tab_history(tab_id);
    });
}

void lb_tab_set_active(LbTabId tab_id, bool active)
{
    run_on_engine([tab_id, active](Lazybird::Engine& engine) {
        engine.set_tab_active(tab_id, active);
    });
}

void lb_tab_set_pinned(LbTabId tab_id, bool pinned)
{
    run_on_engine([tab_id, pinned](Lazybird::Engine& engine) {
        engine.set_tab_pinned(tab_id, pinned);
    });
}

void lb_tab_unload(LbTabId tab_id)
{
    run_on_engine([tab_id](Lazybird::Engine& engine) {
        engine.unload_tab(tab_id);
    });
}

int64_t lb_tab_unload_check(LbTabId tab_id, uint32_t timeout_ms)
{
    return ask_engine<int64_t>(timeout_ms, [tab_id](Lazybird::Engine& engine) { return engine.tabs_unloaded_along(tab_id); })
        .value_or(LB_UNLOAD_CHECK_UNKNOWN);
}

bool lb_tab_may_ask_before_closing(LbTabId tab_id, uint32_t timeout_ms)
{
    return ask_engine<bool>(timeout_ms, [tab_id](Lazybird::Engine& engine) {
        auto* view = engine.find_tab(tab_id);
        return view && view->needs_beforeunload_check();
    }).value_or(true);
}

void lb_tab_ask_to_close(LbTabId tab_id)
{
    run_on_engine([tab_id](Lazybird::Engine& engine) {
        if (auto* view = engine.find_tab(tab_id))
            view->ask_to_close();
        else
            engine.callbacks().close_answered(engine.callbacks().context, tab_id, true);
    });
}

bool lb_tab_still_agrees_to_close(LbTabId tab_id, uint32_t timeout_ms)
{
    return ask_engine<bool>(timeout_ms, [tab_id](Lazybird::Engine& engine) {
        auto* view = engine.find_tab(tab_id);
        return !view || !view->needs_beforeunload_check() || view->still_agrees_to_close();
    }).value_or(true);
}

void lb_tab_click_extension_action(LbTabId tab_id, char const* extension_id, size_t extension_id_length, uint32_t button, bool is_middle_click, uint32_t modifiers)
{
    if (button > LB_EXTENSION_BUTTON_PAGE_ACTION)
        return;
    run_on_engine([tab_id, button, is_middle_click, modifiers, extension_id = copy_string(extension_id, extension_id_length)](Lazybird::Engine& engine) {
        engine.click_extension_action(tab_id, extension_id, static_cast<WebView::ExtensionButton>(button), is_middle_click, modifiers);
    });
}

void lb_tab_open_extension_options(LbTabId tab_id, char const* extension_id, size_t extension_id_length)
{
    run_on_engine([tab_id, extension_id = copy_string(extension_id, extension_id_length)](Lazybird::Engine& engine) {
        engine.open_extension_options(tab_id, extension_id);
    });
}

void lb_engine_set_extension_pinned(char const* extension_id, size_t extension_id_length, bool pinned)
{
    run_on_engine([extension_id = copy_string(extension_id, extension_id_length), pinned](Lazybird::Engine& engine) {
        engine.set_extension_pinned(extension_id, pinned);
    });
}

void lb_engine_extension_popup_shown(LbTabId popup_tab)
{
    run_on_engine([popup_tab](Lazybird::Engine& engine) { engine.extension_popup_shown(popup_tab); });
}

void lb_engine_close_extension_popup(LbTabId owner_tab)
{
    run_on_engine([owner_tab](Lazybird::Engine& engine) { engine.close_extension_popup_of(owner_tab); });
}

void lb_tab_toggle_extension_sidebar(LbTabId tab_id, char const* extension_id, size_t extension_id_length)
{
    run_on_engine([tab_id, extension_id = copy_string(extension_id, extension_id_length)](Lazybird::Engine& engine) {
        engine.toggle_extension_sidebar(tab_id, extension_id);
    });
}

void lb_extension_sidebar_placed(LbTabId sidebar_tab)
{
    run_on_engine([sidebar_tab](Lazybird::Engine& engine) { engine.extension_sidebar_placed(sidebar_tab); });
}

void lb_extension_sidebar_close(LbTabId sidebar_tab)
{
    run_on_engine([sidebar_tab](Lazybird::Engine& engine) { engine.close_extension_sidebar_by_user(sidebar_tab); });
}

void lb_picture_in_picture_close(LbTabId tab_id)
{
    run_on_engine([tab_id](Lazybird::Engine& engine) { engine.close_picture_in_picture(tab_id); });
}

void lb_engine_send_extension_actions(void)
{
    run_on_engine([](Lazybird::Engine& engine) { engine.send_extension_actions(); });
}

void lb_tab_request_preview(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.request_preview(); });
}

void lb_tab_take_screenshot(LbTabId tab_id, uint64_t request_id, bool full_page)
{
    run_on_tab(tab_id, [request_id, full_page](Lazybird::View& view) { view.capture_screenshot(request_id, full_page); });
}

void lb_engine_set_split_tab(LbWindowId window, LbTabId tab_id)
{
    run_on_engine([window, tab_id](Lazybird::Engine& engine) {
        engine.set_split_tab(window, tab_id == 0 ? Optional<LbTabId> {} : Optional<LbTabId> { tab_id });
    });
}

void lb_tab_set_focused(LbTabId tab_id, bool focused)
{
    run_on_tab(tab_id, [focused](Lazybird::View& view) {
        view.set_has_system_focus(focused);
    });
}

void lb_tab_resize(LbTabId tab_id, uint32_t width, uint32_t height, double device_pixel_ratio)
{
    run_on_engine([tab_id, size = device_pixel_size(width, height), device_pixel_ratio](Lazybird::Engine& engine) {
        engine.resize_tab(tab_id, size, device_pixel_ratio);
    });
}

void lb_tab_load(LbTabId tab_id, char const* text, size_t text_length, uint32_t destination_kind, bool from_location_bar)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length), destination_kind, from_location_bar](Lazybird::View& view) {
        auto url = Lazybird::Engine::url_for_destination(text, destination_kind);
        if (!url.has_value()) {
            warnln("Lazybird: Not a URL: {}", text);
            return;
        }
        if (from_location_bar)
            view.set_next_history_visit_transition(WebView::HistoryVisitTransition::Omnibox);
        view.load_from_browser_ui(*url);
    });
}

void lb_tab_go_back(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) {
        if (view.can_navigate_back())
            view.traverse_the_history_by_delta(-1);
    });
}

void lb_tab_go_forward(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) {
        if (view.can_navigate_forward())
            view.traverse_the_history_by_delta(1);
    });
}

void lb_tab_query_session_history(LbTabId tab_id, bool back)
{
    run_on_tab(tab_id, [back](Lazybird::View& view) { view.send_session_history(back); });
}

void lb_tab_go_to_history_step(LbTabId tab_id, int32_t step)
{
    run_on_tab(tab_id, [step](Lazybird::View& view) { view.traverse_the_history_to_step(step); });
}

void lb_tab_find(LbTabId tab_id, char const* text, size_t text_length, bool case_sensitive)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length), case_sensitive](Lazybird::View& view) {
        view.find_in_page(Utf16String::from_utf8_with_replacement_character(text.view()), case_sensitive ? CaseSensitivity::CaseSensitive : CaseSensitivity::CaseInsensitive);
    });
}

void lb_tab_find_next(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.find_in_page_next_match(); });
}

void lb_tab_find_previous(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.find_in_page_previous_match(); });
}

void lb_tab_find_end(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.find_in_page_end(); });
}

void lb_tab_evaluate(LbTabId tab_id, uint64_t request_id, char const* script, size_t script_length)
{
    run_on_tab(tab_id, [request_id, script = copy_string(script, script_length)](Lazybird::View& view) {
        view.evaluate(request_id, script);
    });
}

void lb_tab_run_script(LbTabId tab_id, char const* script, size_t script_length)
{
    run_on_tab(tab_id, [script = copy_string(script, script_length)](Lazybird::View& view) {
        view.run_script(script);
    });
}

void lb_tab_reload(LbTabId tab_id, bool bypass_cache)
{
    run_on_tab(tab_id, [bypass_cache](Lazybird::View& view) {
        view.reload(bypass_cache ? WebView::BypassCache::Yes : WebView::BypassCache::No);
    });
}

void lb_tab_stop(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) {
        view.stop_loading();
    });
}

void lb_tab_view_source(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.get_source(); });
}

void lb_engine_open_devtools(void)
{
    run_on_engine([](Lazybird::Engine& engine) { engine.open_devtools(); });
}

void lb_engine_close_devtools(void)
{
    run_on_engine([](Lazybird::Engine& engine) { engine.close_devtools(); });
}

void lb_engine_record_notifications(void)
{
    run_on_engine([](Lazybird::Engine& engine) { engine.record_notifications(); });
}

void lb_engine_click_notification(char const* title, size_t title_length)
{
    run_on_engine([title = copy_string(title, title_length)](Lazybird::Engine& engine) {
        engine.click_notification(title);
    });
}

void lb_tab_answer_passkey_prompt(LbTabId tab_id, uint64_t request_id, bool answered, uint32_t choice, char const* pin, size_t pin_length)
{
    run_on_tab(tab_id, [request_id, answered, choice, has_pin = pin != nullptr, pin = copy_string(pin, pin_length)](Lazybird::View& view) {
        Optional<String> pin_string;
        if (answered && has_pin)
            pin_string = String::from_utf8_with_replacement_character(pin);
        view.answer_passkey_prompt(request_id, answered, choice, move(pin_string));
    });
}

void lb_tab_answer_external_url(LbTabId tab_id, uint64_t request_id, bool accepted)
{
    run_on_tab(tab_id, [request_id, accepted](Lazybird::View& view) { view.answer_external_url(request_id, accepted); });
}

void lb_tab_answer_authentication(LbTabId tab_id, uint64_t request_id, bool signed_in, char const* username, size_t username_length, char const* password, size_t password_length)
{
    Optional<WebView::AuthenticationStore::Credentials> credentials;
    if (signed_in)
        credentials = WebView::AuthenticationStore::Credentials { .username = ByteString(username, username_length), .password = ByteString(password, password_length) };
    run_on_tab(tab_id, [request_id, credentials = move(credentials)](Lazybird::View& view) mutable { view.authentication_closed(request_id, move(credentials)); });
}

void lb_tab_answer_paste(LbTabId tab_id, uint64_t request_id, bool accepted)
{
    run_on_tab(tab_id, [request_id, accepted](Lazybird::View& view) { view.answer_paste(request_id, accepted); });
}

void lb_tab_set_muted(LbTabId tab_id, bool muted)
{
    run_on_tab(tab_id, [muted](Lazybird::View& view) { view.set_muted(muted); });
}

void lb_tab_stop_sharing_display(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.stop_sharing_display(); });
}

void lb_tab_watch_site_settings(LbTabId tab_id, bool watch)
{
    run_on_tab(tab_id, [watch](Lazybird::View& view) { view.watch_site_settings(watch); });
}

void lb_tab_set_site_autoplay(LbTabId tab_id, char const* origin, size_t origin_length, bool has_policy, uint32_t policy)
{
    if (has_policy && policy > LB_AUTOPLAY_BLOCK)
        return;
    Optional<Web::HTML::AutoplayPolicy> autoplay;
    if (has_policy)
        autoplay = static_cast<Web::HTML::AutoplayPolicy>(policy);
    run_on_tab(tab_id, [origin = copy_string(origin, origin_length), autoplay](Lazybird::View& view) { view.set_site_autoplay(origin, autoplay); });
}

void lb_tab_set_site_force_dark(LbTabId tab_id, char const* origin, size_t origin_length, bool enabled)
{
    run_on_tab(tab_id, [origin = copy_string(origin, origin_length), enabled](Lazybird::View& view) { view.set_site_force_dark(origin, enabled); });
}

void lb_tab_set_site_content_blocking(LbTabId tab_id, char const* origin, size_t origin_length, bool enabled)
{
    run_on_tab(tab_id, [origin = copy_string(origin, origin_length), enabled](Lazybird::View& view) { view.set_site_content_blocking(origin, enabled); });
}

void lb_tab_set_site_permission(LbTabId tab_id, char const* origin, size_t origin_length, uint32_t permission, uint32_t decision)
{
    if (permission > LB_PERMISSION_NOTIFICATIONS || decision > LB_PERMISSION_DECISION_ASK)
        return;
    auto name = static_cast<Web::Permissions::PermissionName>(permission);
    Optional<WebView::PermissionDecision> choice;
    switch (decision) {
    case LB_PERMISSION_DECISION_ALLOW:
        choice = WebView::PermissionDecision::Allow;
        break;
    case LB_PERMISSION_DECISION_ALLOW_ONCE:
        choice = WebView::PermissionDecision::AllowOnce;
        break;
    case LB_PERMISSION_DECISION_BLOCK:
        choice = WebView::PermissionDecision::Block;
        break;
    default:
        break;
    }
    run_on_tab(tab_id, [origin = copy_string(origin, origin_length), name, choice](Lazybird::View& view) { view.set_site_permission(origin, name, choice); });
}

void lb_tab_reset_site_settings(LbTabId tab_id, char const* origin, size_t origin_length)
{
    run_on_tab(tab_id, [origin = copy_string(origin, origin_length)](Lazybird::View& view) { view.reset_site_settings(origin); });
}

void lb_tab_zoom(LbTabId tab_id, uint32_t zoom)
{
    run_on_tab(tab_id, [zoom](Lazybird::View& view) {
        switch (zoom) {
        case LB_ZOOM_IN:
            view.zoom_in();
            break;
        case LB_ZOOM_OUT:
            view.zoom_out();
            break;
        case LB_ZOOM_RESET:
            view.reset_zoom();
            break;
        default:
            break;
        }
    });
}

void lb_tab_media_key(LbTabId tab_id, uint32_t key)
{
    if (key > LB_MEDIA_KEY_STOP)
        return;
    run_on_tab(tab_id, [key](Lazybird::View& view) {
        view.handle_media_key(static_cast<LbMediaKey>(key));
    });
}

void lb_tab_edit(LbTabId tab_id, uint32_t command)
{
    if (command > LB_EDIT_REDO)
        return;
    run_on_tab(tab_id, [command](Lazybird::View& view) {
        view.handle_edit_command(static_cast<LbEditCommand>(command));
    });
}

void lb_tab_pinch_event(LbTabId tab_id, float x, float y, double scale_delta, uint32_t modifiers, bool continues_gesture)
{
    run_on_tab(tab_id, [x, y, scale_delta, modifiers, continues_gesture](Lazybird::View& view) {
        view.handle_pinch_event(x, y, scale_delta, modifiers, continues_gesture);
    });
}

void lb_tab_mouse_event(LbTabId tab_id, LbMouseEvent const* event)
{
    run_on_tab(tab_id, [copy = *event](Lazybird::View& view) {
        view.handle_mouse_event(copy);
    });
}

void lb_tab_drag_event(LbTabId tab_id, uint32_t type, float x, float y, uint32_t modifiers, LbString const* paths, size_t path_count)
{
    Vector<ByteString> file_paths;
    for (size_t i = 0; i < path_count; ++i)
        file_paths.append(copy_string(paths[i].characters, paths[i].length));
    run_on_tab(tab_id, [type, x, y, modifiers, file_paths = move(file_paths)](Lazybird::View& view) {
        view.handle_drag_event(static_cast<LbDragEventType>(type), x, y, modifiers, file_paths);
    });
}

void lb_tab_key_event(LbTabId tab_id, LbKeyEvent const* event)
{
    run_on_tab(tab_id, [copy = *event, key = copy_string(event->key, event->key_length), text = copy_string(event->text, event->text_length)](Lazybird::View& view) mutable {
        // The strings of the event are valid only during the call that passed them. So the event points to the copies.
        copy.key = key.characters();
        copy.key_length = key.length();
        copy.text = text.characters();
        copy.text_length = text.length();
        view.handle_key_event(copy);
    });
}

void lb_tab_context_menu_action(LbTabId tab_id, uint32_t action, uint32_t argument)
{
    if (action > LB_CONTEXT_MENU_LOOK_UP)
        return;
    run_on_tab(tab_id, [action, argument](Lazybird::View& view) {
        view.do_context_menu_action(static_cast<LbContextMenuAction>(action), argument);
    });
}

void lb_tab_look_up(LbTabId tab_id, int32_t x, int32_t y)
{
    run_on_tab(tab_id, [x, y](Lazybird::View& view) { view.look_up({ x, y }); });
}

void lb_tab_request_accessibility_tree(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.send_accessibility_tree(); });
}

void lb_tab_accessibility_action(LbTabId tab_id, int64_t node_id, uint32_t action, double number, char const* text, size_t text_length, uint32_t selection_start, uint32_t selection_end)
{
    if (action > LB_ACCESSIBILITY_ACTION_SET_TEXT_SELECTION)
        return;
    run_on_tab(tab_id, [node_id, action, number, text = copy_string(text, text_length), selection_start, selection_end](Lazybird::View& view) {
        WebView::AccessibilityActionValue value;
        switch (action) {
        case LB_ACCESSIBILITY_ACTION_SET_VALUE:
            value = number;
            break;
        case LB_ACCESSIBILITY_ACTION_SET_TEXT:
        case LB_ACCESSIBILITY_ACTION_REPLACE_SELECTED_TEXT:
            value = Utf16String::from_utf8_with_replacement_character(text);
            break;
        case LB_ACCESSIBILITY_ACTION_SET_TEXT_SELECTION:
            value = WebView::AccessibilityTextRange { selection_start, selection_end };
            break;
        default:
            break;
        }
        view.do_accessibility_action(node_id, static_cast<LbAccessibilityAction>(action), move(value));
    });
}

void lb_tab_pointer_captured(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.did_capture_pointer(); });
}

void lb_tab_exit_pointer_lock(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.exit_pointer_lock(); });
}

void lb_tab_click_extension_menu_item(LbTabId tab_id, uint64_t item_id, uint32_t modifiers)
{
    run_on_tab(tab_id, [item_id, modifiers](Lazybird::View& view) {
        view.click_extension_menu_item(item_id, modifiers);
    });
}

void lb_tab_open_extension_menu(LbTabId tab_id, uint64_t menu_id, uint32_t owner, char const* owner_id, size_t owner_id_length)
{
    if (owner > LB_EXTENSION_MENU_OF_TOOLS)
        return;
    run_on_tab(tab_id, [menu_id, owner, owner_id = copy_string(owner_id, owner_id_length)](Lazybird::View& view) {
        view.open_extension_menu(menu_id, static_cast<LbExtensionMenuOwner>(owner), owner_id);
    });
}

void lb_tab_hide_extension_menu(LbTabId tab_id, uint64_t menu_id)
{
    run_on_tab(tab_id, [menu_id](Lazybird::View& view) { view.hide_extension_menu(menu_id); });
}

void lb_tab_select_dropdown_closed(LbTabId tab_id, uint64_t request_id, bool has_item, uint32_t item_id)
{
    run_on_tab(tab_id, [request_id, item = has_item ? Optional<u32> { item_id } : Optional<u32> {}](Lazybird::View& view) {
        view.answer_select_dropdown(request_id, item);
    });
}

void lb_tab_set_marked_text(LbTabId tab_id, char const* text, size_t text_length)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length)](Lazybird::View& view) {
        view.set_marked_text_from_input_method(Utf16String::from_utf8(text));
    });
}

void lb_tab_commit_text(LbTabId tab_id, char const* text, size_t text_length)
{
    run_on_tab(tab_id, [text = copy_string(text, text_length)](Lazybird::View& view) {
        view.commit_text_from_input_method(Utf16String::from_utf8(text));
    });
}

void lb_tab_unmark_text(LbTabId tab_id)
{
    run_on_tab(tab_id, [](Lazybird::View& view) { view.unmark_text_from_input_method(); });
}

void lb_tab_permission_prompt_shown(LbTabId tab_id, uint64_t request_id)
{
    run_on_tab(tab_id, [request_id](Lazybird::View& view) { view.permission_prompt_shown(request_id); });
}

void lb_tab_answer_permission_prompt(LbTabId tab_id, uint64_t request_id, uint32_t outcome, char const* device_id, size_t device_id_length, bool open_system_settings)
{
    run_on_tab(tab_id, [request_id, outcome, device_id = copy_string(device_id, device_id_length), open_system_settings](Lazybird::View& view) {
        view.answer_permission_prompt(request_id, outcome, device_id, open_system_settings);
    });
}

void lb_tab_dialog_closed(LbTabId tab_id, bool accepted, char const* text, size_t text_length)
{
    Optional<ByteString> response;
    if (text)
        response = ByteString { StringView { text, text_length } };
    run_on_tab(tab_id, [accepted, response = move(response)](Lazybird::View& view) mutable {
        view.dialog_closed(accepted, move(response));
    });
}

void lb_tab_file_picker_closed(LbTabId tab_id, LbString const* paths, size_t path_count)
{
    Vector<ByteString> file_paths;
    for (size_t i = 0; i < path_count; ++i)
        file_paths.append(copy_string(paths[i].characters, paths[i].length));
    run_on_tab(tab_id, [file_paths = move(file_paths)](Lazybird::View& view) {
        Vector<Web::HTML::SelectedFile> selected_files;
        for (auto const& path : file_paths) {
            if (auto file = WebView::create_selected_file(path); file.is_error())
                warnln("Lazybird: Unable to open {}: {}", path, file.error());
            else
                selected_files.append(file.release_value());
        }
        view.file_picker_closed(move(selected_files));
    });
}

void lb_tab_date_picker_closed(LbTabId tab_id, bool has_value, char const* value, size_t value_length)
{
    Optional<Utf16String> picked;
    if (has_value)
        picked = Utf16String::from_utf8_with_replacement_character(StringView { value, value_length });
    run_on_tab(tab_id, [picked = move(picked)](Lazybird::View& view) mutable {
        view.date_picker_closed(move(picked));
    });
}

void lb_tab_color_picker_update(LbTabId tab_id, uint64_t picker_id, bool has_color, uint32_t color, bool closed)
{
    Optional<Color> picked;
    if (has_color)
        picked = Color(color >> 24, (color >> 16) & 0xff, (color >> 8) & 0xff, color & 0xff);
    run_on_tab(tab_id, [picker_id, picked, closed](Lazybird::View& view) {
        view.color_picker_update(picker_id, picked, closed ? Web::HTML::ColorPickerUpdateState::Closed : Web::HTML::ColorPickerUpdateState::Update);
    });
}

void lb_engine_query_suggestions(uint64_t query_id, char const* text, size_t text_length, bool is_private)
{
    run_on_engine([query_id, is_private, text = copy_string(text, text_length)](Lazybird::Engine& engine) {
        engine.places().query_suggestions(query_id, String::from_utf8_with_replacement_character(text), is_private ? WebView::IsPrivate::Yes : WebView::IsPrivate::No);
    });
}

void lb_engine_cancel_suggestions(void)
{
    run_on_engine([](Lazybird::Engine& engine) {
        engine.places().cancel_suggestions();
    });
}

void lb_tab_extension_input_changed(LbTabId tab_id, uint64_t extension_load, uint64_t query_id, char const* text, size_t text_length)
{
    run_on_tab(tab_id, [extension_load, query_id, text = copy_string(text, text_length)](Lazybird::View& view) {
        WebView::ExtensionOmnibox::change(view, extension_load, query_id, String::from_utf8_with_replacement_character(text));
    });
}

void lb_tab_extension_input_entered(LbTabId tab_id, uint64_t extension_load, uint64_t suggestion_id, char const* text, size_t text_length, bool in_new_tab)
{
    run_on_tab(tab_id, [extension_load, suggestion_id, in_new_tab, text = copy_string(text, text_length)](Lazybird::View& view) {
        WebView::ExtensionOmnibox::enter(view, extension_load, String::from_utf8_with_replacement_character(text), in_new_tab ? "newForegroundTab"sv : "currentTab"sv, suggestion_id);
    });
}

void lb_tab_delete_extension_suggestion(LbTabId tab_id, uint64_t extension_load, uint64_t suggestion_id)
{
    run_on_tab(tab_id, [extension_load, suggestion_id](Lazybird::View& view) {
        WebView::ExtensionOmnibox::delete_suggestion(view, extension_load, suggestion_id);
    });
}

void lb_engine_record_location_bar_use(char const* input, size_t input_length, char const* destination,
    size_t destination_length, uint32_t destination_kind, bool was_explicit)
{
    run_on_engine([input = copy_string(input, input_length), destination = copy_string(destination, destination_length), destination_kind, was_explicit](Lazybird::Engine& engine) {
        engine.places().record_location_bar_use({
            .input = String::from_utf8_with_replacement_character(input),
            .destination_kind = destination_kind == LB_LOCATION_BAR_DESTINATION_SEARCH ? WebView::OmniboxDestinationKind::Search : WebView::OmniboxDestinationKind::URL,
            .destination = String::from_utf8_with_replacement_character(destination),
            .was_explicit = was_explicit,
        });
    });
}

void lb_engine_query_top_sites(uint64_t request_id, size_t limit)
{
    run_on_engine([request_id, limit](Lazybird::Engine& engine) {
        engine.places().send_top_sites(request_id, limit);
    });
}

void lb_engine_query_site_details(char const* address, size_t address_length)
{
    run_on_engine([address = copy_string(address, address_length)](Lazybird::Engine& engine) {
        engine.places().send_details_for_address(address);
    });
}

void lb_engine_install_extension(char const* path, size_t path_length)
{
    run_on_engine([path = copy_string(path, path_length)](Lazybird::Engine& engine) {
        engine.begin_extension_install(path);
    });
}

void lb_engine_answer_extension_prompt(uint32_t kind, uint64_t request_id, bool accepted)
{
    run_on_engine([kind, request_id, accepted](Lazybird::Engine& engine) {
        if (kind == LB_EXTENSION_PROMPT_INSTALL)
            engine.answer_extension_install(request_id, accepted);
        else
            engine.answer_extension_permission_prompt(request_id, accepted);
    });
}

void lb_engine_set_system_appearance(bool dark)
{
    auto colors = Lazybird::read_system_colors();
    run_on_engine([dark, colors](Lazybird::Engine& engine) {
        engine.set_system_appearance(dark, colors);
    });
}

void lb_bookmark_add(LbTabId tab_id, char const* folder, size_t folder_length, char const* url, size_t url_length, char const* title, size_t title_length, size_t index)
{
    run_on_engine([tab_id, index, folder = copy_id(folder, folder_length), url = copy_string(url, url_length), title = copy_title(title, title_length)](Lazybird::Engine& engine) {
        auto parsed_url = parse_bookmark_url(engine, url);
        if (!parsed_url.has_value())
            return;
        Lazybird::PageFavicon favicon;
        if (auto* view = engine.find_tab(tab_id); view && view->url() == *parsed_url)
            favicon = view->favicon();
        auto added = engine.places().bookmarks().add_bookmark(parsed_url.release_value(), title, favicon.hash, folder, favicon.is_root, index);
        engine.places().synced_bookmarks().tell_user_unless_saved(added.has_value(), "Lazybird can't save the bookmark"sv);
    });
}

void lb_bookmark_add_folder(char const* parent, size_t parent_length, char const* title, size_t title_length)
{
    run_on_engine([parent = copy_id(parent, parent_length), title = copy_title(title, title_length)](Lazybird::Engine& engine) {
        auto added = engine.places().bookmarks().add_folder(title, parent);
        engine.places().synced_bookmarks().tell_user_unless_saved(added.has_value(), "Lazybird can't save the bookmark folder"sv);
    });
}

void lb_bookmark_edit(char const* id, size_t id_length, char const* url, size_t url_length, char const* title, size_t title_length)
{
    run_on_engine([id = copy_string(id, id_length), url = copy_string(url, url_length), title = copy_title(title, title_length)](Lazybird::Engine& engine) {
        auto parsed_url = parse_bookmark_url(engine, url);
        if (!parsed_url.has_value())
            return;
        auto edited = engine.places().bookmarks().edit_bookmark(id, parsed_url.release_value(), title, {});
        engine.places().synced_bookmarks().tell_user_unless_saved(edited, "Lazybird can't save the change to the bookmark"sv);
    });
}

void lb_bookmark_rename_folder(char const* id, size_t id_length, char const* title, size_t title_length)
{
    run_on_engine([id = copy_string(id, id_length), title = copy_title(title, title_length)](Lazybird::Engine& engine) {
        auto edited = engine.places().bookmarks().edit_folder(id, title);
        engine.places().synced_bookmarks().tell_user_unless_saved(edited, "Lazybird can't save the change to the bookmark folder"sv);
    });
}

void lb_bookmark_move(char const* id, size_t id_length, char const* folder, size_t folder_length, size_t index)
{
    run_on_engine([id = copy_id(id, id_length), folder = copy_id(folder, folder_length), index](Lazybird::Engine& engine) {
        if (id.has_value())
            engine.places().bookmarks().move_item(*id, folder, index);
    });
}

void lb_bookmark_remove(char const* id, size_t id_length)
{
    run_on_engine([id = copy_id(id, id_length)](Lazybird::Engine& engine) {
        if (id.has_value())
            engine.places().bookmarks().remove_item(*id);
    });
}

void lb_bookmarks_apply(char const* expected, size_t expected_length, char const* items, size_t items_length)
{
    run_on_engine([expected = copy_string(expected, expected_length), items = copy_string(items, items_length)](Lazybird::Engine& engine) {
        if (auto json = JsonValue::from_string(items); !json.is_error() && json.value().is_array())
            engine.places().synced_bookmarks().apply_synced(expected, json.value().as_array());
    });
}

void lb_history_query(uint64_t request_id, int64_t visited_since, int64_t visited_until)
{
    run_on_engine([=](Lazybird::Engine& engine) {
        engine.places().send_history_pages(request_id, visited_since, visited_until);
    });
}

void lb_history_apply(char const* changes, size_t changes_length)
{
    run_on_engine([changes = copy_string(changes, changes_length)](Lazybird::Engine& engine) {
        if (auto json = JsonValue::from_string(changes); !json.is_error() && json.value().is_object())
            engine.places().apply_synced_history(json.value().as_object());
    });
}

void lb_engine_set_closed_sessions(char const* sessions, size_t sessions_length)
{
    run_on_engine([sessions = copy_string(sessions, sessions_length)](Lazybird::Engine& engine) {
        engine.set_closed_sessions(sessions);
    });
}

void lb_closed_session_reopened(uint64_t request_id, LbTabId tab, LbWindowId window)
{
    run_on_engine([request_id, tab, window](Lazybird::Engine& engine) { engine.closed_session_reopened(request_id, tab, window); });
}

void lb_closed_session_forgotten(uint64_t request_id, bool forgotten)
{
    run_on_engine([request_id, forgotten](Lazybird::Engine& engine) { engine.closed_session_forgotten(request_id, forgotten); });
}

static void send_to_bookmarks_page(uint64_t page_id, StringView message)
{
    run_on_engine([page_id, message](Lazybird::Engine&) {
        if (auto* page = WebView::ApplicationWebUI::find(page_id))
            page->send_to_page(MUST(String::from_utf8(message)), {});
    });
}

void lb_bookmarks_page_move_selection(uint64_t page_id)
{
    send_to_bookmarks_page(page_id, "moveSelectedItems"sv);
}

void lb_bookmarks_page_delete_selection(uint64_t page_id)
{
    send_to_bookmarks_page(page_id, "deleteSelectedItems"sv);
}

void lb_engine_set_show_bookmarks_bar(uint32_t show)
{
    if (show > LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE)
        return;
    run_on_engine([show](Lazybird::Engine&) {
        auto& settings = WebView::Application::settings();
        auto appearance = settings.appearance();
        appearance.show_bookmarks_bar = static_cast<WebView::ShowBookmarksBar>(show);
        settings.set_appearance(appearance);
    });
}

void lb_engine_download_action(uint64_t id, uint32_t action)
{
    run_on_engine([shown_id = id, action](Lazybird::Engine& engine) {
        auto id = Lazybird::ladybird_download_id(shown_id);
        if (!id.has_value()) {
            // A download of an earlier run has ended, so it can only be removed.
            if (action == LB_DOWNLOAD_REMOVE && engine.download_history())
                engine.download_history()->remove_earlier_download(shown_id);
            return;
        }
        auto& downloader = engine.file_downloader();
        switch (action) {
        case LB_DOWNLOAD_PAUSE:
            downloader.pause_download(*id);
            break;
        case LB_DOWNLOAD_RESUME:
            downloader.resume_download(*id);
            break;
        case LB_DOWNLOAD_CANCEL:
            downloader.cancel_download(*id);
            break;
        case LB_DOWNLOAD_RETRY:
            downloader.retry_download(*id);
            break;
        case LB_DOWNLOAD_REMOVE:
            downloader.remove_inactive_download(*id);
            break;
        default:
            break;
        }
    });
}

void lb_engine_send_downloads(void)
{
    run_on_engine([](Lazybird::Engine& engine) { engine.send_downloads(); });
}

void lb_engine_set_tab_settings(LbTabSettings const* settings)
{
    run_on_engine([settings = *settings](Lazybird::Engine& engine) {
        engine.set_tab_settings(settings);
    });
}

void lb_engine_set_search_engine(char const* name, size_t name_length, bool suggestions)
{
    run_on_engine([name = copy_string(name, name_length), suggestions](Lazybird::Engine& engine) {
        engine.set_search_engine(name, suggestions);
    });
}

void lb_engine_set_content_blocking(bool enabled)
{
    run_on_engine([enabled](Lazybird::Engine& engine) { engine.set_content_blocking(enabled); });
}

void lb_engine_set_filter_list_enabled(char const* identifier, size_t identifier_length, bool enabled)
{
    run_on_engine([identifier = copy_string(identifier, identifier_length), enabled](Lazybird::Engine& engine) {
        engine.set_filter_list_enabled(identifier, enabled);
    });
}

void lb_engine_set_color_theme(char const* name, size_t name_length)
{
    run_on_engine([name = copy_string(name, name_length)](Lazybird::Engine& engine) { engine.set_color_theme(name); });
}

void lb_engine_complete_first_run(void)
{
    run_on_engine([](Lazybird::Engine& engine) { engine.complete_first_run(); });
}

uint32_t lb_system_accent_color(void)
{
    auto accent = Lazybird::read_system_colors().accent;
    return (static_cast<u32>(accent.red()) << 24) | (static_cast<u32>(accent.green()) << 16) | (static_cast<u32>(accent.blue()) << 8) | accent.alpha();
}

char const* lb_ladybird_commit(void)
{
    // The view is of a string literal, which ends with a NUL.
    return WebView::LADYBIRD_COMMIT.characters_without_null_termination();
}

void lb_engine_clipboard_read(uint64_t request_id, char const* text, size_t text_length, uint8_t const* web_custom_data, size_t web_custom_data_length)
{
    ByteString clipboard_text;
    if (text)
        clipboard_text = ByteString { StringView { text, text_length } };
    ByteString clipboard_web_custom_data;
    if (web_custom_data)
        clipboard_web_custom_data = ByteString { ReadonlyBytes { web_custom_data, web_custom_data_length } };
    run_on_engine([request_id, clipboard_text = move(clipboard_text), clipboard_web_custom_data = move(clipboard_web_custom_data)](Lazybird::Engine&) mutable {
        Lazybird::system_clipboard_was_read(request_id, move(clipboard_text), move(clipboard_web_custom_data));
    });
}

void lb_engine_save_path_chosen(uint64_t request_id, char const* path, size_t path_length)
{
    Optional<ByteString> chosen_path;
    if (path)
        chosen_path = ByteString { StringView { path, path_length } };
    run_on_engine([request_id, chosen_path = move(chosen_path)](Lazybird::Engine& engine) mutable {
        engine.save_path_chosen(request_id, move(chosen_path));
    });
}
}
