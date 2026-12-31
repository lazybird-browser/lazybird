/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWakeLock/DisplaySleepInhibitor.h>
#include <LibWebCommon/WebView/Debugger.h>
#include <LibWebView/AccessibilityTreeManager.h>
#include <LibWebView/HeadlessWebView.h>

#include "Places.h"
#include "lazybird_bridge.h"

namespace Lazybird {

class Engine;

// The ID of the touchpad gesture that a wheel event is part of. The shell uses it to track a swipe.
struct ShellGestureData : Web::BrowserInputData {
    explicit ShellGestureData(u64 gesture)
        : gesture(gesture)
    {
    }

    u64 gesture { 0 };
};

// The Compositor commits the frames of the active tab into the remote layer of the page host. Without a remote layer,
// the page presents its frames from CPU memory, and the tab sends them to the shell to paint.
class View final : public WebView::HeadlessWebView {
public:
    // Without a traversable, the tab gets a page of its own. With a traversable, the tab shows the traversable that a
    // page opened.
    static ErrorOr<NonnullOwnPtr<View>> create(Engine&, LbTabId, WebView::IsPrivate, Web::DevicePixelSize, double device_pixel_ratio, Optional<WebView::CanonicalTraversable&> = {});
    static ErrorOr<NonnullOwnPtr<View>> create_extension_popup(Engine&, LbTabId, WebView::ViewImplementation& owner_view);
    // `window_id` is Ladybird's ID of the window, which the sidebar's page reports to its extension.
    static ErrorOr<NonnullOwnPtr<View>> create_extension_sidebar(Engine&, LbTabId, WebView::ViewImplementation& tab, u64 window_id);
    // The view of a picture-in-picture window shows the traversable that Ladybird made for the owner's video.
    static ErrorOr<NonnullOwnPtr<View>> create_picture_in_picture(Engine&, LbTabId, WebView::ViewImplementation& owner_view, WebView::CanonicalTraversable&, Web::DevicePixelSize, double device_pixel_ratio);

    virtual ~View() override;

    LbTabId tab_id() const { return m_tab_id; }
    // The favicon of the page. A private view tells of none, as the profile doesn't keep it.
    PageFavicon const& favicon() const { return m_favicon; }

    // Tells the shell the page's background again, for a tab that the shell learns of only now.
    void report_page_background();

    void resize(Web::DevicePixelSize, double device_pixel_ratio);
    void set_active(bool);
    void close();
    // Closes the view, as close() does, but the shell keeps the tab. The tab loads its page again when the user shows it.
    void close_to_discard();
    // Lets the page ask the user to stay, and tells the shell whether the tab may close.
    void ask_to_close();
    bool still_agrees_to_close();
    bool is_discarding() const { return m_discarding; }
    // Whether the tab closes already, or its page asks the user whether to leave it.
    bool has_pending_close() const { return m_closing || m_asking_to_close; }
    // The user asked to unload the tab. Ladybird unloads it with the other tabs that its process shows, so that the
    // process ends. If it cannot, this returns why, for the user.
    Optional<StringView> unload_by_user_or_explain();

    void handle_mouse_event(LbMouseEvent const&);
    void handle_pinch_event(float x, float y, double scale_delta, u32 modifiers, bool continues_gesture);
    void handle_drag_event(LbDragEventType, float x, float y, u32 modifiers, Vector<ByteString> const& paths);
    void handle_key_event(LbKeyEvent const&);
    void handle_media_key(LbMediaKey);
    void handle_edit_command(LbEditCommand);
    void do_context_menu_action(LbContextMenuAction, u32 argument);
    void click_extension_menu_item(u64 item_id, u32 modifiers);
    bool has_tools_items(WebView::Extension const&) const;
    void open_extension_menu(u64 menu_id, LbExtensionMenuOwner, StringView owner_id);
    void hide_extension_menu(u64 menu_id);
    void tools_item_icons_did_change();
    void look_up(Gfx::IntPoint position);

    // Sends the whole accessibility tree to the shell, and from then on each change to it.
    void send_accessibility_tree();
    void do_accessibility_action(i64 node_id, LbAccessibilityAction, WebView::AccessibilityActionValue);

    // Does nothing when the frames go through the remote layer.
    void send_frame();

    void apply_theme(Core::AnonymousBuffer const& theme, bool dark);

    void answer_select_dropdown(u64 request_id, Optional<u32> item_id);
    void dialog_closed(bool accepted, Optional<ByteString> text);
    // An extension popup takes over the dialog hooks. Call this to make the shell show the page's dialogs again.
    void install_dialog_hooks();

    // Sends all the state of the tab again, also what did not change. A window that takes the tab over needs it.
    void send_state();
    void send_url(URL::URL const&);

    // Runs the script in the page's console. A result that is not a string comes back empty.
    void evaluate(u64 request_id, ByteString const& script);
    void run_script(ByteString const& script);

    void request_preview();
    void send_session_history(bool back);
    void capture_screenshot(u64 request_id, bool full_page);
    bool has_pending_dialog() const { return m_pending_dialog.has_value(); }
    // The shell knows an extension's popup only once it is ready to show, so the popup holds its dialog until then.
    void release_held_dialog();

    void set_muted(bool);

    void answer_external_url(u64 request_id, bool accepted);
    void answer_paste(u64 request_id, bool accepted);
    // If answered is false, the user closed the step of the WebAuthn ceremony without an answer.
    void answer_passkey_prompt(u64 request_id, bool answered, u32 choice, Optional<String> pin);

    void watch_site_settings(bool);
    void set_site_autoplay(ByteString const& origin, Optional<Web::HTML::AutoplayPolicy>);
    void set_site_force_dark(ByteString const& origin, bool);
    void set_site_content_blocking(ByteString const& origin, bool);
    void set_site_permission(ByteString const& origin, Web::Permissions::PermissionName, Optional<WebView::PermissionDecision>);
    void reset_site_settings(ByteString const& origin);

    void permission_prompt_shown(u64 request_id);
    void ignore_permission_prompts();
    void answer_permission_prompt(u64 request_id, u32 outcome, ByteString const& device_id, bool open_system_settings);

private:
    View(Engine&, LbTabId, WebView::IsPrivate, Web::DevicePixelSize, double device_pixel_ratio);

    struct PendingPermissionPrompt {
        u64 id { 0 };
        WebView::PermissionPromptRequest request;
        WebView::PermissionPromptCallback callback;
    };

    // Returns false when the image cannot be shown.
    bool send_image_cursor(Gfx::ImageCursor const&) const;

    // ^WebView::ViewImplementation
    virtual void update_zoom() override;
    virtual void prepare_page_for_navigable(WebView::WebContentPage&) override;
    virtual void did_change_state() override;
    virtual void content_settings_changed() override;
    virtual void autoplay_settings_changed() override;
    virtual void did_accept_presented_backing_store(i32 bitmap_id, Gfx::IntRect damage_rect) override;
    virtual void did_present_frame_in_remote_layer(Gfx::IntSize, double device_pixel_ratio) override;
    virtual WebView::ViewImplementation* create_view_for_new_tab_or_window(WebView::IsPrivate) override;
    virtual void did_request_context_menu(WebView::ContextMenuRequest) override;
    virtual void did_make_link_to_highlight(Optional<URL::URL>) override;
    virtual void did_change_session_history(WebView::SessionHistorySnapshot const&, URL::URL const&) override;
    virtual void did_visit_page(URL::URL const&, Optional<String> const& title, WebView::HistoryVisitTransition) override;
    virtual void did_change_visited_page_title(URL::URL const&, String const& title) override;
    virtual void read_clipboard_item(Function<void(Web::Clipboard::SystemClipboardItem)>) const override;
    virtual bool supports_discarding() const override;
    virtual void did_request_discard(u64 generation) override;

    void send_navigation_state();
    // Sends the part of the bitmap of this size, from its top left.
    void send_screenshot(u64 request_id, Gfx::Bitmap const*, Gfx::IntSize);
    void send_tab_indicators();
    void send_shared_displays();
    void send_site_settings();
    bool is_still_at_site(ByteString const& origin);
    void install_navigation_hooks();
    void install_pointer_hooks();
    void install_window_hooks();
    void install_picker_hooks();
    void install_prompt_hooks();
    void install_passkey_hooks();
    void install_accessibility_hooks();
    void send_accessibility_nodes(bool whole_tree, ReadonlySpan<WebView::AccessibilityNodeData const*>, ReadonlySpan<i64> removed_ids);
    void send_accessibility_focus();
    // If the user did not answer the previous step, this answers it with nothing.
    u64 begin_passkey_step(LbPasskeyStep);
    void send_passkey_prompt(u64 request_id, LbPasskeyStep, u32 kind, String const& site, Vector<ByteString> const& options = {}, ReadonlyBytes qr_code = {});
    struct Dialog {
        LbDialogKind kind;
        // Empty for an opaque origin, and none when the tab's page itself asks.
        Optional<ByteString> frame_origin;
        ByteString message;
        ByteString default_text;
    };
    void send_dialog(Dialog);
    void send_question_withdrawn(LbPageQuestion);
    Optional<ByteString> frame_origin_for_dialog(URL::Origin const&) const;
    void send_dictionary_lookup(WebView::DictionaryLookup const&, Gfx::IntPoint position);
    void send_extension_menu(u64 menu_id, WebView::ExtensionMenu);
    void send_extension_menu_icons(u64 menu_id, WebView::ExtensionMenu const&);
    void append_tools_items(WebView::ExtensionMenu&);
    void click_tools_item(u64 item_id, u32 modifiers);
    void send_select_dropdown(u64 request_id, Gfx::IntRect select_rect, Vector<Web::HTML::SelectItem> const&);
    void send_permission_prompt(WebView::PermissionPromptRequest const&, WebView::PermissionPromptCallback);
    // Takes the prompts away from the shell, and returns them without an answer.
    Vector<PendingPermissionPrompt> withdraw_permission_prompts();

    // The tabs that the callback opens do not become active.
    template<typename Callback>
    void open_in_background_tab(Callback&&);
    template<typename Callback>
    void open_in_new_window(Callback&&);

    Engine& m_engine;
    LbTabId m_tab_id { 0 };
    // Keeps the display awake while the page holds a screen wake lock.
    Optional<WakeLock::DisplaySleepInhibitor> m_display_sleep_inhibitor;
    PageFavicon m_favicon;
    bool m_closing { false };
    bool m_asking_to_close { false };
    // The documents of the page and its frames when the page let the user close the tab.
    Vector<Web::HTML::CrossProcessId> m_documents_that_agreed_to_close;
    bool m_is_picture_in_picture { false };
    bool m_discarding { false };
    bool m_has_presented_in_remote_layer { false };
    Optional<bool> m_reported_can_go_back;
    Optional<bool> m_reported_can_go_forward;
    Optional<u32> m_reported_indicators;
    // Ladybird reports the page's background with every frame. The shell hears only of a change.
    Optional<u32> m_reported_page_background;
    bool m_reported_muted { false };
    Vector<ScreenCapture::SourceDescription> m_reported_shared_displays;
    bool m_watches_site_settings { false };
    bool m_activates_new_tab { true };
    bool m_opens_new_window { false };
    // Ladybird decides that a middle-click or a ⌘-click opens its link in a background tab, but does not pass that on
    // to create_view_for_new_tab_or_window(). So the view remembers what the last click was.
    bool m_last_click_opens_background_tab { false };
    Optional<WebView::ContextMenuRequest> m_context_menu;
    struct ToolsItem {
        // The extension's own ID of the item, as JSON.
        String id_json;
        // The path of the item's icon until the icon is decoded.
        Optional<String> awaited_icon_path;
    };
    // The last menu of an extension's button.
    struct ButtonMenu {
        u64 menu_id { 0 };
        String extension_id;
        WebView::ExtensionButton button { WebView::ExtensionButton::Action };
        // The items for the Tools menu that the button's menu showed.
        Vector<ToolsItem> tools_items;
    };
    Optional<ButtonMenu> m_button_menu;
    struct ToolsMenu {
        u64 menu_id { 0 };
        String extension_id;
    };
    Optional<ToolsMenu> m_tools_menu;
    Optional<URL::URL> m_context_menu_search_url;
    Optional<URL::URL> m_link_to_highlight;
    bool m_copies_link_to_highlight_when_made { false };
    u64 m_select_dropdown_id { 0 };
    Optional<LbDialogKind> m_pending_dialog;
    Optional<Dialog> m_held_dialog;
    bool m_shown_in_shell { true };
    Function<void(bool)> m_before_unload_callback;
    Vector<PendingPermissionPrompt> m_permission_prompts;
    u64 m_next_permission_prompt_id { 1 };
    // The view keeps one question of each kind. A new question answers the previous one with no.
    struct PendingQuestion {
        u64 id { 0 };
        Function<void(bool)> callback;
    };
    Optional<PendingQuestion> m_external_url_question;
    Optional<PendingQuestion> m_paste_question;
    struct PendingPasskeyStep {
        u64 id { 0 };
        LbPasskeyStep step { LB_PASSKEY_STEP_MESSAGE };
        WebView::PasskeyChoiceCallback on_choice;
        Function<void(Optional<String>)> on_pin;
        Function<void()> on_cancel;
    };
    Optional<PendingPasskeyStep> m_passkey_step;
    u64 m_next_question_id { 1 };
    // In device pixels.
    Gfx::IntPoint m_last_mouse_position;
    // The tree that the shell holds, once it asked for one.
    OwnPtr<WebView::AccessibilityTreeManager> m_accessibility_tree;
    // The whole tree was asked for. The changes before it comes are to a tree that the view no longer holds.
    bool m_accessibility_whole_tree_pending { false };
    Optional<i64> m_reported_accessibility_focus;
};

}
