/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWebView/HeadlessWebView.h>

#include "zanybird_bridge.h"

namespace Zanybird {

class Engine;

// A tab. The Compositor commits the frames of the active tab's page into the remote layer of the page host, which the
// shell shows. Without one, the page presents frames from CPU memory, which the tab hands to the shell to paint.
class View final : public WebView::HeadlessWebView {
public:
    // Opens a tab with a page of its own, or one that shows the traversable that a page opened. A private tab is in the
    // private session, which ends once its last tab closes.
    static ErrorOr<NonnullOwnPtr<View>> create(Engine&, ZbTabId, WebView::IsPrivate, Web::DevicePixelSize, double device_pixel_ratio, Optional<WebView::CanonicalTraversable&> = {});
    // The view of the popup of an extension's toolbar button, which is part of the tab whose button it is.
    static ErrorOr<NonnullOwnPtr<View>> create_extension_popup(Engine&, ZbTabId, WebView::ViewImplementation& owner_view);

    virtual ~View() override;

    ZbTabId tab_id() const { return m_tab_id; }

    void resize(Web::DevicePixelSize, double device_pixel_ratio);
    void set_active(bool);
    void close();

    void handle_mouse_event(ZbMouseEvent const&);
    void handle_pinch_event(float x, float y, double scale_delta, u32 modifiers, bool continues_gesture);
    void handle_key_event(ZbKeyEvent const&);
    void handle_edit_command(ZbEditCommand);
    void do_context_menu_action(ZbContextMenuAction, u32 argument);

    // Hands the shell the frame on display, unless the frames go through the remote layer.
    void send_frame();

    // Gives the page the palette of the appearance it follows.
    void apply_theme(Core::AnonymousBuffer const& theme, bool dark);

    // The user answered the dialog the page asked for.
    void dialog_closed(bool accepted, Optional<ByteString> text);
    // Has the shell show the page's dialogs, as after an extension popup took them over.
    void install_dialog_hooks();

    // Tells the shell the tab's title, URL and navigation state again, as for a window that takes the tab over.
    void send_state();

    // Runs the script as the page's console would, and hands the shell what it came to.
    void evaluate(u64 request_id, ByteString const& script);

    // Hands the shell a small picture of the frame that the Compositor last showed of the page.
    void request_preview();
    // Hands the shell a screenshot of the frame on display, or of the whole page, by the ID it asked with.
    void capture_screenshot(u64 request_id, bool full_page);
    bool has_pending_dialog() const { return m_pending_dialog.has_value(); }

    // The shell shows a permission prompt of the page, or the user answered it.
    void set_muted(bool);

    // The user answered whether the page may open its link with another application, or read the clipboard.
    void answer_external_url(u64 request_id, bool accepted);
    void answer_paste(u64 request_id, bool accepted);
    // The user answered the step of a WebAuthn ceremony: with an option or a PIN, or with nothing.
    void answer_passkey_prompt(u64 request_id, bool answered, u32 choice, Optional<String> pin);

    // Sends the settings of the site of the page whenever they change, while the shell shows them.
    void watch_site_settings(bool);
    void set_site_autoplay(Optional<Web::HTML::AutoplayPolicy>);
    void set_site_force_dark(bool);
    void set_site_content_blocking(bool);
    void set_site_permission(Web::Permissions::PermissionName, Optional<WebView::PermissionDecision>);
    void reset_site_settings();

    void permission_prompt_shown(u64 request_id);
    void answer_permission_prompt(u64 request_id, u32 outcome, ByteString const& device_id, bool open_system_settings);

private:
    View(Engine&, ZbTabId, WebView::IsPrivate, Web::DevicePixelSize, double device_pixel_ratio);

    // ^WebView::ViewImplementation
    virtual void update_zoom() override;
    virtual void did_change_state() override;
    virtual void content_settings_changed() override;
    virtual void autoplay_settings_changed() override;
    virtual void did_accept_presented_backing_store(i32 bitmap_id, Gfx::IntRect damage_rect) override;
    virtual void did_present_frame_in_remote_layer(Gfx::IntSize, double device_pixel_ratio) override;
    virtual WebView::ViewImplementation* create_view_for_new_tab_or_window(WebView::IsPrivate) override;
    virtual void did_request_context_menu(WebView::ContextMenuRequest) override;
    virtual void did_visit_page(URL::URL const&, Optional<String> const& title, WebView::HistoryVisitTransition) override;
    virtual void did_change_visited_page_title(URL::URL const&, String const& title) override;
    virtual void did_receive_screenshot(Badge<WebView::ViewImplementation>, Gfx::ShareableBitmap const&) override;

    void send_navigation_state();
    void send_screenshot(u64 request_id, Gfx::Bitmap const*);
    void send_tab_indicators();
    void send_site_settings();
    void install_passkey_hooks();
    // Starts a step of a WebAuthn ceremony, which answers the step before it with nothing if the user left it open.
    u64 begin_passkey_step(ZbPasskeyStep);
    void send_passkey_prompt(u64 request_id, ZbPasskeyStep, u32 kind, String const& site, Vector<ByteString> const& options = {}, ReadonlyBytes qr_code = {});
    void send_dialog(ZbDialogKind, ByteString const& message, ByteString const& default_text);
    void send_select_dropdown(u64 request_id, Gfx::IntRect select_rect, Vector<Web::HTML::SelectItem> const&);
    void send_permission_prompt(WebView::PermissionPromptRequest const&, WebView::PermissionPromptCallback);

    // Opens a tab that the user does not switch to, as for "Open Link in New Tab".
    template<typename Callback>
    void open_in_background_tab(Callback&&);

    Engine& m_engine;
    ZbTabId m_tab_id { 0 };
    bool m_closing { false };
    bool m_has_presented_in_remote_layer { false };
    Optional<bool> m_reported_can_go_back;
    Optional<bool> m_reported_can_go_forward;
    Optional<u32> m_reported_indicators;
    bool m_reported_muted { false };
    bool m_watches_site_settings { false };
    // Whether the next tab that this view opens for its page becomes the active one.
    bool m_activates_new_tab { true };
    // What the last context menu was opened on, which the user's pick acts on.
    Optional<WebView::ContextMenuRequest> m_context_menu;
    Optional<URL::URL> m_context_menu_search_url;
    Optional<ZbDialogKind> m_pending_dialog;
    Function<void(bool)> m_before_unload_callback;
    // The scripts that evaluate() ran, oldest first, whose results come back in order.
    Vector<u64> m_pending_evaluations;
    // The permission prompts that the shell shows, oldest first, by the IDs it answers them with.
    struct PendingPermissionPrompt {
        u64 id { 0 };
        WebView::PermissionPromptRequest request;
        WebView::PermissionPromptCallback callback;
    };
    Vector<PendingPermissionPrompt> m_permission_prompts;
    u64 m_next_permission_prompt_id { 1 };
    // The questions about opening an external application and reading the clipboard, each with the ID the shell
    // answers it with. The engine asks one of each at a time.
    struct PendingQuestion {
        u64 id { 0 };
        Function<void(bool)> callback;
    };
    Optional<PendingQuestion> m_external_url_question;
    Optional<PendingQuestion> m_paste_question;
    // The step of a WebAuthn ceremony that the shell shows, with what answers it.
    struct PendingPasskeyStep {
        u64 id { 0 };
        ZbPasskeyStep step { ZB_PASSKEY_STEP_MESSAGE };
        WebView::PasskeyChoiceCallback on_choice;
        Function<void(Optional<String>)> on_pin;
        Function<void()> on_cancel;
    };
    Optional<PendingPasskeyStep> m_passkey_step;
    u64 m_next_question_id { 1 };
    // The screenshot of the whole page that the shell asked for, by its ID, which did_receive_screenshot() brings.
    // NB: A screenshot that the engine drops, as when the page changes, never comes, so a later one takes its place.
    Optional<u64> m_pending_full_page_screenshot;
    // Where the pointer last was over the page, in device pixels, which a tooltip shows next to.
    Gfx::IntPoint m_last_mouse_position;
};

}
