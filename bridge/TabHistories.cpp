/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/HashTable.h>
#include <LibDatabase/ResultRow.h>
#include <LibWebView/Application.h>
#include <UI/Qt/SessionStore.h>

#include "TabHistories.h"

namespace Lazybird {

OwnPtr<TabHistories> TabHistories::open()
{
    if (WebView::Application::browser_options().disable_sql_database == WebView::DisableSQLDatabase::Yes)
        return {};
    auto opened = [&]() -> ErrorOr<NonnullOwnPtr<TabHistories>> {
        // Deleting a tab's row deletes its history, through the foreign keys.
        auto database = TRY(Database::Database::create(WebView::Application::profile().paths().data, "lazybird-tab-histories"sv, { .foreign_keys = Database::Database::ForeignKeys::Yes }));
        if (TRY(Ladybird::SessionStore::migrate_schema(database)) != Database::MigrationOutcome::Success)
            return Error::from_string_literal("The database is of a newer version");
        // Ladybird keeps each tab under a window's row. The shell's session holds the windows, so one row stands for all.
        auto insert_session = TRY(database->prepare_statement("INSERT OR IGNORE INTO Sessions (id, kind, closed_time, active_tab_index) VALUES (1, 0, 0, 0);"sv));
        TRY(database->try_execute_statement(insert_session, {}));
        auto snapshot_statements = TRY(Ladybird::prepare_session_history_snapshot_statements(database));
        Statements statements {
            .upsert_tab = TRY(database->prepare_statement("INSERT INTO SessionTabs (id, session_id, tab_ordinal, active_url, current_used_step_index) VALUES (:id, 1, 0, '', :current_used_step_index) ON CONFLICT (id) DO UPDATE SET current_used_step_index = excluded.current_used_step_index;"sv)),
            .select_tab = TRY(database->prepare_statement("SELECT current_used_step_index FROM SessionTabs WHERE id = :id;"sv)),
            .delete_tab = TRY(database->prepare_statement("DELETE FROM SessionTabs WHERE id = :id;"sv)),
            .select_tab_keys = TRY(database->prepare_statement("SELECT id FROM SessionTabs;"sv)),
        };
        return adopt_nonnull_own_or_enomem(new (nothrow) TabHistories(move(database), move(snapshot_statements), statements));
    }();
    if (opened.is_error()) {
        warnln("Lazybird: Unable to open the database of the tabs' histories: {}", opened.error());
        return {};
    }
    return opened.release_value();
}

TabHistories::TabHistories(NonnullRefPtr<Database::Database> database, Ladybird::SessionHistorySnapshotStatements snapshot_statements, Statements statements)
    : m_database(move(database))
    , m_snapshot_statements(move(snapshot_statements))
    , m_statements(statements)
{
}

Optional<WebView::SessionHistorySnapshot> TabHistories::load(u64 key)
{
    auto snapshot = [&]() -> ErrorOr<Optional<WebView::SessionHistorySnapshot>> {
        Optional<i64> current_used_step_index;
        TRY(m_database->try_execute_bound_statement(m_statements.select_tab, [&](auto& bind) -> ErrorOr<void> { return bind("id"sv, static_cast<i64>(key)); }, [&](Database::ResultRow& row) -> ErrorOr<void> {
            current_used_step_index = TRY(row.read_integer<i64>("current_used_step_index"sv));
            return {}; }));
        if (!current_used_step_index.has_value() || *current_used_step_index < 0)
            return Optional<WebView::SessionHistorySnapshot> {};
        return TRY(Ladybird::load_session_history_snapshot(*m_database, m_snapshot_statements, static_cast<i64>(key), static_cast<size_t>(*current_used_step_index)));
    }();
    if (snapshot.is_error()) {
        warnln("Lazybird: Unable to read the history of a tab: {}", snapshot.error());
        return {};
    }
    return snapshot.release_value();
}

void TabHistories::store(u64 key, WebView::SessionHistorySnapshot const& snapshot)
{
    if (Ladybird::validate_session_history_snapshot_storable(snapshot).is_error()) {
        delete_tab(key);
        return;
    }
    auto stored = m_database->transaction([&]() -> ErrorOr<void> {
        TRY(m_database->try_execute_bound_statement(m_statements.upsert_tab, [&](auto& bind) -> ErrorOr<void> {
            TRY(bind("id"sv, static_cast<i64>(key)));
            return bind("current_used_step_index"sv, static_cast<i64>(snapshot.current_used_step_index));
        }));
        TRY(Ladybird::delete_session_history_snapshot(*m_database, m_snapshot_statements, static_cast<i64>(key)));
        return Ladybird::store_session_history_snapshot(*m_database, m_snapshot_statements, static_cast<i64>(key), snapshot);
    });
    if (stored.is_error())
        warnln("Lazybird: Unable to save the history of a tab: {}", stored.error());
}

void TabHistories::delete_tab(u64 key)
{
    auto deleted = m_database->try_execute_bound_statement(m_statements.delete_tab, [&](auto& bind) -> ErrorOr<void> { return bind("id"sv, static_cast<i64>(key)); });
    if (deleted.is_error())
        warnln("Lazybird: Unable to delete the history of a tab: {}", deleted.error());
}

void TabHistories::keep_only(ReadonlySpan<u64> keys)
{
    HashTable<u64> kept;
    for (auto key : keys)
        kept.set(key);
    Vector<u64> stored;
    auto read = m_database->try_execute_bound_statement(m_statements.select_tab_keys, [](auto&) -> ErrorOr<void> { return {}; }, [&](Database::ResultRow& row) -> ErrorOr<void> {
        stored.append(static_cast<u64>(TRY(row.read_integer<i64>("id"sv))));
        return {}; });
    if (read.is_error()) {
        warnln("Lazybird: Unable to read the tabs' histories: {}", read.error());
        return;
    }
    for (auto key : stored) {
        if (!kept.contains(key))
            delete_tab(key);
    }
}

}
