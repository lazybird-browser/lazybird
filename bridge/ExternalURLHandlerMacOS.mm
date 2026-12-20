/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/AtomicRefCounted.h>
#include <AK/ByteString.h>
#include <LibCore/EventLoop.h>

#include "ExternalURLHandler.h"

#import <AppKit/AppKit.h>

namespace Lazybird {

static NSString* ns_string(StringView string)
{
    return [[NSString alloc] initWithBytes:string.characters_without_null_termination()
                                    length:string.length()
                                  encoding:NSUTF8StringEncoding];
}

static NSURL* ns_url(URL::URL const& url)
{
    auto serialized = url.serialize().to_byte_string();
    return [NSURL URLWithString:ns_string(serialized.view())];
}

static String string_from_ns_string(NSString* string)
{
    char const* utf8 = [string UTF8String];
    return utf8 ? String::from_utf8_with_replacement_character(StringView { utf8, strlen(utf8) }) : String {};
}

// AppKit answers a launch on a queue of its own. This class calls the launch callback on the thread that started the
// launch.
class LaunchCompletion final : public AtomicRefCounted<LaunchCompletion> {
public:
    explicit LaunchCompletion(WebView::ExternalURLHandler::LaunchCallback callback)
        : m_event_loop(Core::EventLoop::current_weak())
        , m_callback(move(callback))
    {
    }

    void complete(bool success)
    {
        m_event_loop->deferred_invoke([callback = move(m_callback), success]() mutable {
            if (callback)
                callback(success);
        });
    }

private:
    NonnullRefPtr<Core::WeakEventLoopReference> m_event_loop;
    WebView::ExternalURLHandler::LaunchCallback m_callback;
};

// This handler finds the application in the same way as Ladybird's own macOS UI.
class AppKitExternalURLHandler final : public WebView::ExternalURLHandler {
public:
    AppKitExternalURLHandler(String application_name, bool is_ladybird, NSURL* application_url)
        : WebView::ExternalURLHandler(move(application_name), is_ladybird)
        , m_application_url(application_url)
    {
    }

    virtual void launch(URL::URL const& url, LaunchCallback callback) const override
    {
        auto* url_to_open = ns_url(url);
        if (url_to_open == nil) {
            callback(false);
            return;
        }

        auto completion = adopt_ref(*new LaunchCompletion(move(callback)));
        [[NSWorkspace sharedWorkspace] openURLs:@[ url_to_open ]
                           withApplicationAtURL:m_application_url
                                  configuration:[NSWorkspaceOpenConfiguration configuration]
                              completionHandler:^(NSRunningApplication* application, NSError* error) {
                                  completion->complete(application != nil && error == nil);
                              }];
    }

private:
    NSURL* m_application_url;
};

void resolve_external_url_handler(URL::URL const& url, WebView::ExternalURLHandlerCallback callback)
{
    RefPtr<WebView::ExternalURLHandler> handler;
    @autoreleasepool {
        auto* url_to_open = ns_url(url);
        auto* application_url = url_to_open ? [[NSWorkspace sharedWorkspace] URLForApplicationToOpenURL:url_to_open] : nil;
        if (application_url != nil) {
            auto* name = [[NSFileManager defaultManager] displayNameAtPath:[application_url path]];
            // The display name ends in ".app" when Finder shows every file's extension.
            if (name != nil && [[name pathExtension] caseInsensitiveCompare:@"app"] == NSOrderedSame)
                name = [name stringByDeletingPathExtension];
            if (name == nil)
                name = [[application_url lastPathComponent] stringByDeletingPathExtension];
            // LibWebView keeps a link in the browser when Ladybird is the application that opens it.
            auto* bundle_identifier = [[NSBundle bundleWithURL:application_url] bundleIdentifier];
            bool is_ladybird = bundle_identifier != nil
                && [bundle_identifier caseInsensitiveCompare:@"org.ladybird.Ladybird"] == NSOrderedSame;
            auto application_name = name == nil ? String {} : string_from_ns_string(name);
            handler = adopt_ref(*new AppKitExternalURLHandler(move(application_name), is_ladybird, application_url));
        }
    }
    callback(move(handler));
}

}
