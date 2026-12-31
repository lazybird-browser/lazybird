/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

// The bridge casts these enums between Ladybird's and those of lazybird_bridge.h. If an update of Ladybird changes the
// order of one, the build stops here, where the cast would silently give another value, such as another permission.

#include <LibWebCommon/HTML/AutoplayPolicy.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/Permissions/Permissions.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/UIEvents/MouseButton.h>
#include <LibWebCommon/WebView/AccessibilityNodeData.h>
#include <LibWebView/ExtensionButton.h>
#include <LibWebView/ExtensionTabs.h>
#include <LibWebView/FileDownloader.h>
#include <LibWebView/Settings.h>

#include "lazybird_bridge.h"

namespace Lazybird {

#define CHECK_SAME(ladybird_value, lb_value) \
    static_assert(static_cast<u64>(ladybird_value) == static_cast<u64>(lb_value))

using Web::Permissions::PermissionName;
CHECK_SAME(PermissionName::Camera, LB_PERMISSION_CAMERA);
CHECK_SAME(PermissionName::Geolocation, LB_PERMISSION_GEOLOCATION);
CHECK_SAME(PermissionName::Microphone, LB_PERMISSION_MICROPHONE);
CHECK_SAME(PermissionName::Notifications, LB_PERMISSION_NOTIFICATIONS);

using WebView::ExtensionButton;
CHECK_SAME(ExtensionButton::Action, LB_EXTENSION_BUTTON_ACTION);
CHECK_SAME(ExtensionButton::PageAction, LB_EXTENSION_BUTTON_PAGE_ACTION);

using Web::HTML::AutoplayPolicy;
CHECK_SAME(AutoplayPolicy::AllowAudioAndVideo, LB_AUTOPLAY_ALLOW);
CHECK_SAME(AutoplayPolicy::BlockAudio, LB_AUTOPLAY_BLOCK_AUDIO);
CHECK_SAME(AutoplayPolicy::BlockAudioAndVideo, LB_AUTOPLAY_BLOCK);

using Web::UIEvents::MouseButton;
CHECK_SAME(MouseButton::Primary, LB_BUTTON_PRIMARY);
CHECK_SAME(MouseButton::Secondary, LB_BUTTON_SECONDARY);
CHECK_SAME(MouseButton::Middle, LB_BUTTON_MIDDLE);
CHECK_SAME(MouseButton::Backward, LB_BUTTON_BACKWARD);
CHECK_SAME(MouseButton::Forward, LB_BUTTON_FORWARD);

using Web::UIEvents::KeyModifier;
CHECK_SAME(KeyModifier::Mod_Alt, LB_MOD_ALT);
CHECK_SAME(KeyModifier::Mod_Ctrl, LB_MOD_CTRL);
CHECK_SAME(KeyModifier::Mod_Shift, LB_MOD_SHIFT);
CHECK_SAME(KeyModifier::Mod_Super, LB_MOD_SUPER);

using Web::ScrollGesturePhase;
CHECK_SAME(ScrollGesturePhase::None, LB_WHEEL_PHASE_NONE);
CHECK_SAME(ScrollGesturePhase::Ongoing, LB_WHEEL_PHASE_ONGOING);
CHECK_SAME(ScrollGesturePhase::Momentum, LB_WHEEL_PHASE_MOMENTUM);
CHECK_SAME(ScrollGesturePhase::Ended, LB_WHEEL_PHASE_ENDED);

using WebView::WindowState;
CHECK_SAME(WindowState::Normal, LB_WINDOW_STATE_NORMAL);
CHECK_SAME(WindowState::Minimized, LB_WINDOW_STATE_MINIMIZED);
CHECK_SAME(WindowState::Maximized, LB_WINDOW_STATE_MAXIMIZED);
CHECK_SAME(WindowState::Fullscreen, LB_WINDOW_STATE_FULLSCREEN);

using WindowRequestKind = WebView::WindowRequest::Kind;
CHECK_SAME(WindowRequestKind::MoveTabs, LB_WINDOW_REQUEST_MOVE_TABS);
CHECK_SAME(WindowRequestKind::ActivateTab, LB_WINDOW_REQUEST_ACTIVATE_TAB);
CHECK_SAME(WindowRequestKind::SetTabPinned, LB_WINDOW_REQUEST_SET_TAB_PINNED);
CHECK_SAME(WindowRequestKind::OpenWindow, LB_WINDOW_REQUEST_OPEN_WINDOW);
CHECK_SAME(WindowRequestKind::ChangeWindow, LB_WINDOW_REQUEST_CHANGE_WINDOW);
CHECK_SAME(WindowRequestKind::RemoveWindow, LB_WINDOW_REQUEST_REMOVE_WINDOW);

using WebView::ShowBookmarksBar;
CHECK_SAME(ShowBookmarksBar::Always, LB_SHOW_BOOKMARKS_BAR_ALWAYS);
CHECK_SAME(ShowBookmarksBar::Never, LB_SHOW_BOOKMARKS_BAR_NEVER);
CHECK_SAME(ShowBookmarksBar::OnHover, LB_SHOW_BOOKMARKS_BAR_ON_HOVER);
CHECK_SAME(ShowBookmarksBar::OnNewTabPage, LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE);

using WebView::ThemePreference;
CHECK_SAME(ThemePreference::System, LB_THEME_PREFERENCE_SYSTEM);
CHECK_SAME(ThemePreference::Light, LB_THEME_PREFERENCE_LIGHT);
CHECK_SAME(ThemePreference::Dark, LB_THEME_PREFERENCE_DARK);

using WebView::HorizontalTabMinWidthPreset;
CHECK_SAME(HorizontalTabMinWidthPreset::Small, LB_HORIZONTAL_TAB_WIDTH_SMALL);
CHECK_SAME(HorizontalTabMinWidthPreset::Medium, LB_HORIZONTAL_TAB_WIDTH_MEDIUM);
CHECK_SAME(HorizontalTabMinWidthPreset::Large, LB_HORIZONTAL_TAB_WIDTH_LARGE);

using DownloadStatus = WebView::FileDownloader::DownloadStatus;
CHECK_SAME(DownloadStatus::InProgress, LB_DOWNLOAD_IN_PROGRESS);
CHECK_SAME(DownloadStatus::Paused, LB_DOWNLOAD_PAUSED);
CHECK_SAME(DownloadStatus::Completed, LB_DOWNLOAD_COMPLETED);
CHECK_SAME(DownloadStatus::Canceled, LB_DOWNLOAD_CANCELED);
CHECK_SAME(DownloadStatus::Failed, LB_DOWNLOAD_FAILED);

using CheckedState = WebView::AccessibilityNodeData::CheckedState;
CHECK_SAME(CheckedState::NotApplicable, LB_ACCESSIBILITY_TRISTATE_NOT_APPLICABLE);
CHECK_SAME(CheckedState::Unchecked, LB_ACCESSIBILITY_TRISTATE_OFF);
CHECK_SAME(CheckedState::Checked, LB_ACCESSIBILITY_TRISTATE_ON);
CHECK_SAME(CheckedState::Mixed, LB_ACCESSIBILITY_TRISTATE_MIXED);

using ExpandedState = WebView::AccessibilityNodeData::ExpandedState;
CHECK_SAME(ExpandedState::NotApplicable, LB_ACCESSIBILITY_TRISTATE_NOT_APPLICABLE);
CHECK_SAME(ExpandedState::Collapsed, LB_ACCESSIBILITY_TRISTATE_OFF);
CHECK_SAME(ExpandedState::Expanded, LB_ACCESSIBILITY_TRISTATE_ON);

using PressedState = WebView::AccessibilityNodeData::PressedState;
CHECK_SAME(PressedState::NotApplicable, LB_ACCESSIBILITY_TRISTATE_NOT_APPLICABLE);
CHECK_SAME(PressedState::NotPressed, LB_ACCESSIBILITY_TRISTATE_OFF);
CHECK_SAME(PressedState::Pressed, LB_ACCESSIBILITY_TRISTATE_ON);
CHECK_SAME(PressedState::Mixed, LB_ACCESSIBILITY_TRISTATE_MIXED);

#undef CHECK_SAME

}
