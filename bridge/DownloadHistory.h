/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/Function.h>
#include <AK/HashMap.h>
#include <AK/NonnullRefPtr.h>
#include <AK/Optional.h>
#include <AK/OwnPtr.h>
#include <AK/Vector.h>
#include <LibDatabase/Database.h>
#include <LibWebView/FileDownloader.h>

#include "lazybird_bridge.h"

namespace Lazybird {

// The shell and about:downloads see other IDs than Ladybird's. A download of an earlier run keeps the ID of its row.
// Ladybird numbers its downloads from 1 again in each run, so its IDs move above every row's. That also keeps
// about:downloads, which lists the highest ID first, newest first. The IDs stay below 2^53, which a JavaScript number
// holds exactly.
static constexpr u64 first_shown_id_of_this_run = 1ull << 52;

inline u64 shown_download_id(u64 ladybird_id) { return ladybird_id + first_shown_id_of_this_run; }

inline Optional<u64> ladybird_download_id(u64 shown_id)
{
    if (shown_id < first_shown_id_of_this_run)
        return {};
    return shown_id - first_shown_id_of_this_run;
}

// Ladybird keeps a download only until the browser quits, unless it can still resume. This keeps the downloads that
// ended, in the profile's lazybird-downloads database, and shows those of earlier runs. Private downloads are never
// kept.
class DownloadHistory final : public WebView::FileDownloaderObserver {
    AK_MAKE_NONCOPYABLE(DownloadHistory);
    AK_MAKE_NONMOVABLE(DownloadHistory);

public:
    AK_ALLOC_WITH_KMALLOC;

    // None when the profile keeps no databases, or the database can't be opened.
    static OwnPtr<DownloadHistory> open(LbCallbacks const&);
    virtual ~DownloadHistory() override = default;

    // The downloads of earlier runs, oldest first, with their shown IDs.
    ReadonlySpan<WebView::FileDownloader::Download> earlier_downloads() const { return m_earlier_downloads; }
    Optional<WebView::FileDownloader::Download const&> earlier_download(u64 shown_id) const;

    void remove_earlier_download(u64 shown_id);
    void remove_earlier_downloads();

    // An open about:downloads page listens here, since Ladybird does not know these downloads.
    Function<void(u64 shown_id)> on_earlier_download_removed;

private:
    struct Statements {
        Database::StatementID insert_download;
        Database::StatementID update_download;
        Database::StatementID delete_download;
        Database::StatementID select_downloads;
    };

    DownloadHistory(NonnullRefPtr<Database::Database>, Statements, LbCallbacks const&);

    virtual void download_added(WebView::FileDownloader::Download const&) override;
    virtual void download_updated(WebView::FileDownloader::Download const&) override;
    virtual void download_removed(u64, WebView::IsPrivate) override;

    void load_earlier_downloads();
    void save(WebView::FileDownloader::Download const&);
    void delete_row(i64 row);

    NonnullRefPtr<Database::Database> m_database;
    Statements m_statements;
    LbCallbacks const& m_callbacks;
    Vector<WebView::FileDownloader::Download> m_earlier_downloads;

    struct SavedDownload {
        i64 row { 0 };
        WebView::FileDownloader::DownloadStatus status;
    };
    // The downloads of this run that have ended, by Ladybird's ID.
    HashMap<u64, SavedDownload> m_saved_downloads;
};

}
