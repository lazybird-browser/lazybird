/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/JsonArray.h>
#include <LibCore/StandardPaths.h>
#include <LibFileSystem/FileSystem.h>
#include <LibWebView/Application.h>
#include <LibWebView/URL.h>
#include <LibWebView/WebUI/ApplicationWebUI.h>

#include "DownloadsPage.h"

namespace Lazybird {

using WebView::FileDownloader;

static StringView status_name(FileDownloader::DownloadStatus status)
{
    switch (status) {
    case FileDownloader::DownloadStatus::InProgress:
        return "in-progress"sv;
    case FileDownloader::DownloadStatus::Paused:
        return "paused"sv;
    case FileDownloader::DownloadStatus::Completed:
        return "completed"sv;
    case FileDownloader::DownloadStatus::Canceled:
        return "canceled"sv;
    case FileDownloader::DownloadStatus::Failed:
        return "failed"sv;
    }
    VERIFY_NOT_REACHED();
}

static String count_text(i64 count, StringView one, StringView many)
{
    return MUST(String::formatted("{} {}", count, count == 1 ? one : many));
}

// The same words as Ladybird's Qt UI.
static String time_remaining_text(AK::Duration time_remaining)
{
    auto seconds = time_remaining.to_seconds();
    if (seconds < 60)
        return MUST(String::formatted("{} left", count_text(max(seconds, static_cast<i64>(1)), "second"sv, "seconds"sv)));
    auto total_minutes = (seconds + 59) / 60;
    if (total_minutes < 60)
        return MUST(String::formatted("{} left", count_text(total_minutes, "minute"sv, "minutes"sv)));
    auto hours = total_minutes / 60;
    auto minutes = total_minutes % 60;
    if (minutes == 0)
        return MUST(String::formatted("{} left", count_text(hours, "hour"sv, "hours"sv)));
    return MUST(String::formatted("{} {} left", count_text(hours, "hour"sv, "hours"sv), count_text(minutes, "minute"sv, "minutes"sv)));
}

static String display_text(StringView path)
{
    return String::from_utf8_with_replacement_character(path, String::WithBOMHandling::No);
}

static bool file_is_missing(FileDownloader::Download const& download)
{
    return download.status == FileDownloader::DownloadStatus::Completed && !FileSystem::exists(download.destination.string());
}

static FileDownloader& downloader()
{
    return WebView::Application::the().file_downloader();
}

DownloadsPage::DownloadsPage(u64 web_ui_id, WebView::IsPrivate is_private, LbCallbacks const& callbacks, DownloadHistory* download_history)
    : m_web_ui_id(web_ui_id)
    , m_is_private(is_private)
    , m_callbacks(callbacks)
    , m_download_history(is_private == WebView::IsPrivate::No ? download_history : nullptr)
    , m_downloads_directory(Core::StandardPaths::downloads_directory())
    , m_home_directory_prefix(ByteString::formatted("{}/", Core::StandardPaths::home_directory()))
{
}

void DownloadsPage::send(String const& name, JsonValue data) const
{
    if (auto* web_ui = WebView::ApplicationWebUI::find(m_web_ui_id))
        web_ui->send_to_page(name, data);
}

bool DownloadsPage::consume_user_activation() const
{
    auto* web_ui = WebView::ApplicationWebUI::find(m_web_ui_id);
    return web_ui && web_ui->consume_user_activation();
}

JsonObject DownloadsPage::serialize(FileDownloader::Download const& download, u64 shown_id) const
{
    auto directory = download.destination.dirname();
    JsonObject serialized;
    serialized.set("id"sv, shown_id);
    serialized.set("url"sv, download.url.serialize());
    serialized.set("fileName"sv, display_text(download.destination.basename()));
    serialized.set("extension"sv, display_text(download.destination.extension()));
    serialized.set("directory"sv, display_text(directory));
    // The page names the folder only when it is not the downloads folder.
    if (directory != m_downloads_directory) {
        auto folder = directory.starts_with(m_home_directory_prefix)
            ? ByteString::formatted("~/{}", directory.substring_view(m_home_directory_prefix.length()))
            : ByteString { directory };
        serialized.set("folder"sv, display_text(folder));
    }
    serialized.set("status"sv, status_name(download.status));
    serialized.set("fileIsMissing"sv, file_is_missing(download));
    serialized.set("downloadedSize"sv, download.downloaded_size);
    serialized.set("totalSize"sv, download.total_size.has_value() ? JsonValue { *download.total_size } : JsonValue {});
    serialized.set("error"sv, download.error.value_or(String {}));
    serialized.set("canResume"sv, download.can_resume);
    serialized.set("canRetry"sv, download.can_retry);
    serialized.set("isWaitingToRetry"sv, download.is_waiting_to_retry);
    serialized.set("bytesPerSecond"sv, download.bytes_per_second.has_value() ? JsonValue { *download.bytes_per_second } : JsonValue {});
    auto time_remaining = download.estimated_time_remaining();
    serialized.set("timeRemaining"sv, time_remaining.has_value() ? JsonValue { time_remaining_text(*time_remaining) } : JsonValue {});

    JsonArray segments;
    auto ladybird_id = ladybird_download_id(shown_id);
    for (auto const& segment : ladybird_id.has_value() ? downloader().segment_progress(*ladybird_id) : Vector<FileDownloader::SegmentProgress> {}) {
        JsonObject serialized_segment;
        serialized_segment.set("start"sv, segment.start_offset);
        serialized_segment.set("end"sv, segment.end_offset);
        serialized_segment.set("next"sv, segment.next_offset);
        segments.must_append(move(serialized_segment));
    }
    serialized.set("segments"sv, move(segments));
    return serialized;
}

void DownloadsPage::load_downloads() const
{
    auto downloads = downloader().downloads_of_session(m_is_private);
    JsonArray serialized;
    if (m_download_history) {
        for (auto const& download : m_download_history->earlier_downloads())
            serialized.must_append(serialize(download, download.id));
    }
    for (auto const& download : downloads)
        serialized.must_append(serialize(download, shown_download_id(download.id)));
    send("loadDownloads"_string, move(serialized));
}

Optional<DownloadsPage::ListedDownload> DownloadsPage::download_of_message(JsonValue const& data) const
{
    if (!data.is_object())
        return {};
    auto shown_id = data.as_object().get_integer<u64>("id"sv);
    if (!shown_id.has_value())
        return {};
    auto ladybird_id = ladybird_download_id(*shown_id);
    if (!ladybird_id.has_value()) {
        if (!m_download_history)
            return {};
        auto download = m_download_history->earlier_download(*shown_id);
        if (!download.has_value())
            return {};
        return ListedDownload { *download, *shown_id, {} };
    }
    auto download = downloader().download(*ladybird_id);
    if (!download.has_value() || download->is_private != m_is_private)
        return {};
    return ListedDownload { *download, *shown_id, ladybird_id };
}

void DownloadsPage::received_message(String const& name, JsonValue const& data)
{
    if (name == "loadDownloads"sv) {
        load_downloads();
        return;
    }
    if (name == "pruneInactiveDownloads"sv) {
        downloader().prune_inactive_downloads(m_is_private);
        if (m_download_history)
            m_download_history->remove_earlier_downloads();
        return;
    }

    auto listed = download_of_message(data);
    if (!listed.has_value())
        return;
    auto const* download = &listed->download;
    if (name == "removeDownload"sv) {
        if (listed->ladybird_id.has_value())
            downloader().remove_inactive_download(*listed->ladybird_id);
        else
            m_download_history->remove_earlier_download(listed->shown_id);
    } else if (name == "cancelDownload"sv || name == "pauseDownload"sv || name == "resumeDownload"sv || name == "retryDownload"sv) {
        // A download of an earlier run has ended, and Ladybird doesn't know it.
        auto id = listed->ladybird_id;
        if (!id.has_value())
            return;
        if (name == "cancelDownload"sv)
            downloader().cancel_download(*id);
        else if (name == "pauseDownload"sv)
            downloader().pause_download(*id);
        else if (name == "resumeDownload"sv)
            downloader().resume_download(*id);
        else
            downloader().retry_download(*id);
    } else if (name == "openDownload"sv || name == "showDownloadInFolder"sv) {
        // Opening a download can run it. So only the user's own click in the page opens one or shows its file.
        if (download->status != FileDownloader::DownloadStatus::Completed || !consume_user_activation())
            return;
        if (file_is_missing(*download)) {
            send("downloadUpdated"_string, serialize(*download, listed->shown_id));
            return;
        }
        auto path = download->destination.string();
        m_callbacks.open_downloaded_file(m_callbacks.context, { .characters = path.characters(), .length = path.length() }, name == "showDownloadInFolder"sv);
    } else if (name == "copyDownloadLink"sv) {
        if (!consume_user_activation())
            return;
        WebView::Application::the().set_clipboard_text(MUST(String::from_byte_string(WebView::url_text_to_copy(download->url))));
    }
}

void DownloadsPage::download_added(FileDownloader::Download const& download)
{
    if (download.is_private == m_is_private)
        send("downloadAdded"_string, serialize(download, shown_download_id(download.id)));
}

void DownloadsPage::download_updated(FileDownloader::Download const& download)
{
    if (download.is_private == m_is_private)
        send("downloadUpdated"_string, serialize(download, shown_download_id(download.id)));
}

void DownloadsPage::download_removed(u64 id, WebView::IsPrivate is_private)
{
    if (is_private == m_is_private)
        send("downloadRemoved"_string, JsonValue { shown_download_id(id) });
}

void DownloadsPage::earlier_download_removed(u64 shown_id)
{
    if (m_download_history)
        send("downloadRemoved"_string, JsonValue { shown_id });
}

}
