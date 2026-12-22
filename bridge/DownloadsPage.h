/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/JsonObject.h>
#include <LibWebView/BrowsingSession.h>
#include <LibWebView/FileDownloader.h>

#include "DownloadHistory.h"
#include "lazybird_bridge.h"

namespace Lazybird {

// about:downloads sends these messages. The downloads page of Ladybird's Qt UI answers the same ones. It lists the
// downloads of its own browsing session only, and those of earlier runs in a page that is not private.
class DownloadsPage final : public WebView::FileDownloaderObserver {
    AK_MAKE_NONCOPYABLE(DownloadsPage);
    AK_MAKE_NONMOVABLE(DownloadsPage);

public:
    AK_ALLOC_WITH_KMALLOC;

    DownloadsPage(u64 web_ui_id, WebView::IsPrivate, LbCallbacks const&, DownloadHistory*);
    virtual ~DownloadsPage() override = default;

    void received_message(String const& name, JsonValue const& data);
    void earlier_download_removed(u64 shown_id);

private:
    virtual void download_added(WebView::FileDownloader::Download const&) override;
    virtual void download_updated(WebView::FileDownloader::Download const&) override;
    virtual void download_removed(u64, WebView::IsPrivate) override;

    void send(String const& name, JsonValue data) const;
    void load_downloads() const;
    JsonObject serialize(WebView::FileDownloader::Download const&, u64 shown_id) const;
    struct ListedDownload {
        WebView::FileDownloader::Download const& download;
        u64 shown_id { 0 };
        // None for a download of an earlier run.
        Optional<u64> ladybird_id;
    };
    Optional<ListedDownload> download_of_message(JsonValue const& data) const;
    bool consume_user_activation() const;

    u64 m_web_ui_id { 0 };
    WebView::IsPrivate m_is_private { WebView::IsPrivate::No };
    LbCallbacks const& m_callbacks;
    DownloadHistory* m_download_history { nullptr };
    ByteString m_downloads_directory;
    ByteString m_home_directory_prefix;
};

}
