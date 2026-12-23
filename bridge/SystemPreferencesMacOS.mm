/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <LibCore/EventLoop.h>

#include "MainThreadMacOS.h"
#include "SystemPreferences.h"

#import <AppKit/AppKit.h>

namespace Lazybird {

static SystemPreferences read_system_preferences()
{
    auto* workspace = NSWorkspace.sharedWorkspace;
    return {
        .prefers_reduced_motion = workspace.accessibilityDisplayShouldReduceMotion == YES,
        .prefers_more_contrast = workspace.accessibilityDisplayShouldIncreaseContrast == YES,
        .scrollbars_always_shown = NSScroller.preferredScrollerStyle == NSScrollerStyleLegacy,
        .scrollbar_track_press_jumps = [NSUserDefaults.standardUserDefaults boolForKey:@"AppleScrollerPagingBehavior"] == YES,
    };
}

void watch_system_preferences(Function<void(SystemPreferences)> on_change)
{
    on_main_thread([engine_event_loop = Core::EventLoop::current_weak(), on_change = move(on_change)]() mutable {
        // The engine watches once, for as long as the app runs.
        static Function<void()> s_send;
        s_send = [engine_event_loop = move(engine_event_loop), on_change = move(on_change)] {
            engine_event_loop->deferred_invoke([&on_change, preferences = read_system_preferences()] { on_change(preferences); });
        };
        auto send = ^(NSNotification*) {
            s_send();
        };
        [NSWorkspace.sharedWorkspace.notificationCenter addObserverForName:NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:send];
        [NSNotificationCenter.defaultCenter addObserverForName:NSPreferredScrollerStyleDidChangeNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:send];
        // The system announces a change of "Click in the scroll bar to" with this notification, which Ladybird's UI and
        // Chromium watch too.
        [NSDistributedNotificationCenter.defaultCenter addObserverForName:@"AppleNoRedisplayAppearancePreferenceChanged" object:nil queue:NSOperationQueue.mainQueue usingBlock:send];
        s_send();
    });
}

Vector<String> system_preferred_languages()
{
    Vector<String> languages;
    for (NSString* language in NSLocale.preferredLanguages) {
        if (auto tag = String::from_utf8(StringView { language.UTF8String, strlen(language.UTF8String) }); !tag.is_error())
            languages.append(tag.release_value());
    }
    return languages;
}

bool system_scrolls_elastically()
{
    return true;
}

}
