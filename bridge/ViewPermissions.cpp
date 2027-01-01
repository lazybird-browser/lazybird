/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWebView/Application.h>
#include <LibWebView/CaptureAuthorizer.h>
#include <LibWebView/Settings.h>

#include "Engine.h"
#include "LbString.h"
#include "View.h"

namespace Lazybird {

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
        .permission = static_cast<uint32_t>(lb_permission_of(request.name)),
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

Vector<View::PendingPermissionPrompt> View::withdraw_permission_prompts()
{
    auto prompts = move(m_permission_prompts);
    auto const& callbacks = m_engine.callbacks();
    // The shell shows the first prompt, so that one goes last and none of the others shows in its place.
    for (auto const& prompt : prompts.in_reverse())
        callbacks.permission_prompt_cancelled(callbacks.context, m_tab_id, prompt.id);
    return prompts;
}

void View::ignore_permission_prompts()
{
    for (auto& prompt : withdraw_permission_prompts())
        prompt.callback(Web::Permissions::PromptOutcome::Ignored);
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
        .origin = lb_string(serialized_origin),
        // A loopback host is potentially trustworthy also over plain HTTP. The location bar does the same.
        .insecure = origin.scheme() != "https"sv && !origin.host().is_loopback_or_localhost(),
        .autoplay = static_cast<uint32_t>(site_autoplay.value_or(autoplay.policy)),
        .default_autoplay = static_cast<uint32_t>(autoplay.policy),
        .autoplay_is_site_choice = site_autoplay.has_value(),
        .force_dark = app_settings.force_dark_for_host(host_for_settings, is_private()),
        .can_force_dark = !host_for_settings.is_empty(),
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

// The page can go to another site between the user's choice and the call that carries it out.
bool View::is_still_at_site(ByteString const& origin)
{
    auto current = permission_origin();
    if (!current.is_opaque() && current.serialize() == origin.view())
        return true;
    // The shell still shows the settings of the other site.
    if (m_watches_site_settings)
        send_site_settings();
    return false;
}

void View::set_site_autoplay(ByteString const& origin, Optional<Web::HTML::AutoplayPolicy> policy)
{
    if (!is_still_at_site(origin))
        return;
    auto site = permission_origin().serialize();
    auto& settings = WebView::Application::settings();
    if (policy.has_value())
        settings.add_autoplay_site_filter(site, *policy);
    else
        settings.remove_autoplay_site_filter(site);
}

void View::set_site_force_dark(ByteString const& origin, bool enabled)
{
    // Ladybird keeps dark mode by the host of the view's URL, which can already be that of the next page.
    if (!is_still_at_site(origin) || url().origin().serialize() != origin.view())
        return;
    if (auto host = current_host_for_settings(); !host.is_empty())
        WebView::Application::settings().set_force_dark_for_host(host, enabled, is_private());
}

void View::set_site_content_blocking(ByteString const& origin, bool enabled)
{
    if (!is_still_at_site(origin))
        return;
    auto snapshot = content_blocking_snapshot();
    if (!snapshot.site.has_value() || !snapshot.can_toggle())
        return;
    if (auto result = WebView::Application::settings().set_content_blocker_enabled_for_site(*snapshot.site, enabled); result.is_error()) {
        warnln("Lazybird: Unable to change content blocking for {}: {}", *snapshot.site, result.error());
        return;
    }
    reload();
}

void View::set_site_permission(ByteString const& origin, Web::Permissions::PermissionName name, Optional<WebView::PermissionDecision> decision)
{
    if (!is_still_at_site(origin))
        return;
    ViewImplementation::set_site_permission(permission_origin(), name, decision);
    // Ladybird keeps permissions apart from the settings. The settings do not report a change to a permission.
    if (m_watches_site_settings)
        send_site_settings();
}

void View::reset_site_settings(ByteString const& origin)
{
    if (!is_still_at_site(origin))
        return;
    auto site = permission_origin();
    auto& settings = WebView::Application::settings();
    settings.remove_autoplay_site_filter(site.serialize());
    if (url().origin().serialize() == origin.view())
        settings.reset_force_dark_for_host(current_host_for_settings(), is_private());
    reset_site_permissions(site);
    if (m_watches_site_settings)
        send_site_settings();
}

}
