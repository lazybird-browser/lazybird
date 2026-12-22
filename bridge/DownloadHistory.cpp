/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/Array.h>
#include <LibURL/Parser.h>
#include <LibWebView/Application.h>

#include "DownloadHistory.h"

namespace Lazybird {

using WebView::FileDownloader;

static constexpr u32 DOWNLOAD_HISTORY_SCHEMA_BASELINE_VERSION = 1u;

static ErrorOr<Database::MigrationOutcome> migrate_schema(Database::Database& database)
{
    auto migrations = to_array<Database::Migration>({
        {
            .version = DOWNLOAD_HISTORY_SCHEMA_BASELINE_VERSION,
            .sql = R"#(
                CREATE TABLE IF NOT EXISTS Downloads (
                    id INTEGER PRIMARY KEY,
                    url TEXT NOT NULL,
                    destination TEXT NOT NULL,
                    status INTEGER NOT NULL,
                    downloaded_size INTEGER NOT NULL,
                    total_size INTEGER NOT NULL,
                    error TEXT NOT NULL,
                    created_time INTEGER NOT NULL
                );
            )#"sv,
        },
    });
    return database.migrate("DownloadHistory"sv, migrations);
}

OwnPtr<DownloadHistory> DownloadHistory::open(LbCallbacks const& callbacks)
{
    if (WebView::Application::browser_options().disable_sql_database == WebView::DisableSQLDatabase::Yes)
        return {};
    auto opened = [&]() -> ErrorOr<NonnullOwnPtr<DownloadHistory>> {
        auto database = TRY(Database::Database::create(WebView::Application::profile().paths().data, "lazybird-downloads"sv));
        if (TRY(migrate_schema(database)) != Database::MigrationOutcome::Success)
            return Error::from_string_literal("The database is of a newer version");
        Statements statements {
            .insert_download = TRY(database->prepare_statement("INSERT INTO Downloads (url, destination, status, downloaded_size, total_size, error, created_time) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id;"sv)),
            .update_download = TRY(database->prepare_statement("UPDATE Downloads SET status = ?, downloaded_size = ?, total_size = ?, error = ? WHERE id = ?;"sv)),
            .delete_download = TRY(database->prepare_statement("DELETE FROM Downloads WHERE id = ?;"sv)),
            .select_downloads = TRY(database->prepare_statement("SELECT id, url, destination, status, downloaded_size, total_size, error, created_time FROM Downloads ORDER BY id;"sv)),
        };
        return adopt_nonnull_own_or_enomem(new (nothrow) DownloadHistory(move(database), statements, callbacks));
    }();
    if (opened.is_error()) {
        warnln("Lazybird: Unable to open the database of the downloads: {}", opened.error());
        return {};
    }
    auto history = opened.release_value();
    history->load_earlier_downloads();
    return history;
}

DownloadHistory::DownloadHistory(NonnullRefPtr<Database::Database> database, Statements statements, LbCallbacks const& callbacks)
    : m_database(move(database))
    , m_statements(statements)
    , m_callbacks(callbacks)
{
}

void DownloadHistory::load_earlier_downloads()
{
    auto loaded = m_database->try_execute_statement(m_statements.select_downloads, [&](auto statement_id) -> ErrorOr<void> {
        auto row = m_database->result_i64_checked(statement_id, 0);
        auto status = m_database->result_i64_checked(statement_id, 3);
        if (row.is_error() || row.value() <= 0 || static_cast<u64>(row.value()) >= first_shown_id_of_this_run)
            return {};
        // Only a download that ended is saved.
        if (status.is_error() || status.value() < static_cast<i64>(FileDownloader::DownloadStatus::Completed) || status.value() > static_cast<i64>(FileDownloader::DownloadStatus::Failed))
            return {};
        auto url = URL::Parser::basic_parse(m_database->result_column<String>(statement_id, 1));
        if (!url.has_value())
            return {};
        auto total_size = m_database->result_column<i64>(statement_id, 5);
        auto error = m_database->result_column<String>(statement_id, 6);
        m_earlier_downloads.append(FileDownloader::Download {
            .id = static_cast<u64>(row.value()),
            .is_private = WebView::IsPrivate::No,
            .private_session_id = {},
            .url = url.release_value(),
            .destination = LexicalPath { m_database->result_column<ByteString>(statement_id, 2) },
            .status = static_cast<FileDownloader::DownloadStatus>(status.value()),
            .downloaded_size = static_cast<u64>(max<i64>(m_database->result_column<i64>(statement_id, 4), 0)),
            .total_size = total_size >= 0 ? Optional<u64> { static_cast<u64>(total_size) } : Optional<u64> {},
            .error = error.is_empty() ? Optional<String> {} : Optional<String> { move(error) },
            .is_detached = false,
            .can_resume = false,
            .can_retry = false,
            .bytes_per_second = {},
            .is_waiting_to_retry = false,
            .created_time = m_database->result_column<UnixDateTime>(statement_id, 7),
        });
        return {};
    });
    if (loaded.is_error())
        warnln("Lazybird: Unable to read the saved downloads: {}", loaded.error());
}

Optional<FileDownloader::Download const&> DownloadHistory::earlier_download(u64 shown_id) const
{
    for (auto const& download : m_earlier_downloads) {
        if (download.id == shown_id)
            return download;
    }
    return {};
}

void DownloadHistory::remove_earlier_download(u64 shown_id)
{
    auto index = m_earlier_downloads.find_first_index_if([&](auto const& download) { return download.id == shown_id; });
    if (!index.has_value())
        return;
    m_earlier_downloads.remove(*index);
    delete_row(static_cast<i64>(shown_id));
    m_callbacks.download_removed(m_callbacks.context, shown_id);
    if (on_earlier_download_removed)
        on_earlier_download_removed(shown_id);
}

void DownloadHistory::remove_earlier_downloads()
{
    while (!m_earlier_downloads.is_empty())
        remove_earlier_download(m_earlier_downloads.last().id);
}

void DownloadHistory::download_added(FileDownloader::Download const& download)
{
    download_updated(download);
}

void DownloadHistory::download_updated(FileDownloader::Download const& download)
{
    if (download.is_private == WebView::IsPrivate::Yes)
        return;
    auto saved = m_saved_downloads.get(download.id);
    if (FileDownloader::status_is_active(download.status)) {
        // A retry runs the download again. If the browser quits before it ends, Ladybird keeps it, to resume.
        if (saved.has_value()) {
            delete_row(saved->row);
            m_saved_downloads.remove(download.id);
        }
        return;
    }
    // Ladybird updates a download that ended only when something about it changes, but not every change is saved.
    if (saved.has_value() && saved->status == download.status)
        return;
    save(download);
}

void DownloadHistory::download_removed(u64 id, WebView::IsPrivate)
{
    if (auto saved = m_saved_downloads.take(id); saved.has_value())
        delete_row(saved->row);
}

void DownloadHistory::save(FileDownloader::Download const& download)
{
    auto total_size = download.total_size.has_value() ? static_cast<i64>(*download.total_size) : -1;
    auto error = download.error.value_or(String {});
    if (auto saved = m_saved_downloads.get(download.id); saved.has_value()) {
        auto updated = m_database->try_execute_statement(m_statements.update_download, {}, static_cast<i64>(download.status), static_cast<i64>(download.downloaded_size), total_size, error, saved->row);
        if (updated.is_error()) {
            warnln("Lazybird: Unable to save a download: {}", updated.error());
            return;
        }
        m_saved_downloads.set(download.id, { saved->row, download.status });
        return;
    }
    Optional<i64> row;
    auto inserted = m_database->try_execute_statement(
        m_statements.insert_download,
        [&](auto statement_id) -> ErrorOr<void> {
            if (auto id = m_database->result_i64_checked(statement_id, 0); !id.is_error())
                row = id.value();
            return {};
        },
        download.url.serialize(),
        download.destination.string(),
        static_cast<i64>(download.status),
        static_cast<i64>(download.downloaded_size),
        total_size,
        error,
        download.created_time);
    if (inserted.is_error() || !row.has_value()) {
        if (inserted.is_error())
            warnln("Lazybird: Unable to save a download: {}", inserted.error());
        return;
    }
    m_saved_downloads.set(download.id, { *row, download.status });
}

void DownloadHistory::delete_row(i64 row)
{
    if (auto deleted = m_database->try_execute_statement(m_statements.delete_download, {}, row); deleted.is_error())
        warnln("Lazybird: Unable to delete a saved download: {}", deleted.error());
}

}
