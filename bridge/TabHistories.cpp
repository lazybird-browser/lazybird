/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/Array.h>
#include <AK/HashTable.h>
#include <LibDatabase/ResultRow.h>
#include <LibWebView/Application.h>

#include "TabHistories.h"

namespace Lazybird {

// The tables of Ladybird's SessionStore that SessionHistorySnapshotStorage reads and writes, as they are after its
// migrations, with SessionTabs cut down to what this store needs. When an update of Ladybird changes them, a new
// migration here changes them in the same way.
static constexpr u32 TAB_HISTORIES_SCHEMA_BASELINE_VERSION = 1u;

static ErrorOr<Database::MigrationOutcome> migrate_schema(Database::Database& database)
{
    auto migrations = to_array<Database::Migration>({
        {
            .version = TAB_HISTORIES_SCHEMA_BASELINE_VERSION,
            .sql = R"#(
                CREATE TABLE IF NOT EXISTS SessionTabs (
                    id INTEGER PRIMARY KEY,
                    current_used_step_index INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS SessionUsedSteps (
                    tab_id INTEGER NOT NULL REFERENCES SessionTabs(id) ON DELETE CASCADE,
                    step_ordinal INTEGER NOT NULL,
                    step INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS SessionHistories (
                    id INTEGER PRIMARY KEY,
                    tab_id INTEGER NOT NULL REFERENCES SessionTabs(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS SessionNestedHistories (
                    parent_history_id INTEGER NOT NULL,
                    parent_entry_ordinal INTEGER NOT NULL,
                    nested_ordinal INTEGER NOT NULL,
                    nested_history_namespace_id INTEGER NOT NULL,
                    nested_history_local_id INTEGER NOT NULL,
                    child_history_id INTEGER NOT NULL UNIQUE REFERENCES SessionHistories(id) ON DELETE CASCADE,
                    FOREIGN KEY (parent_history_id, parent_entry_ordinal) REFERENCES SessionEntries(history_id, entry_ordinal) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS SessionEntries (
                    id INTEGER PRIMARY KEY,
                    history_id INTEGER NOT NULL REFERENCES SessionHistories(id) ON DELETE CASCADE,
                    entry_ordinal INTEGER NOT NULL,
                    step INTEGER NOT NULL,
                    url TEXT NOT NULL,
                    document_state_namespace_id INTEGER NOT NULL,
                    document_state_local_id INTEGER NOT NULL,
                    classic_state BLOB NOT NULL,
                    navigation_state BLOB NOT NULL,
                    navigation_api_key TEXT NOT NULL,
                    navigation_api_id TEXT NOT NULL,
                    scroll_restoration_mode INTEGER NOT NULL,
                    scroll_x_raw INTEGER,
                    scroll_y_raw INTEGER,
                    origin_kind INTEGER NOT NULL,
                    origin_nonce BLOB,
                    origin_scheme TEXT,
                    origin_host TEXT,
                    origin_port INTEGER,
                    origin_domain TEXT,
                    initiator_origin_kind INTEGER NOT NULL,
                    initiator_origin_nonce BLOB,
                    initiator_origin_scheme TEXT,
                    initiator_origin_host TEXT,
                    initiator_origin_port INTEGER,
                    initiator_origin_domain TEXT,
                    referrer_kind INTEGER NOT NULL,
                    referrer_url TEXT,
                    referrer_policy INTEGER NOT NULL,
                    resource_kind INTEGER NOT NULL,
                    resource_string TEXT,
                    about_base_url TEXT,
                    navigable_target_name TEXT NOT NULL,
                    ever_populated INTEGER NOT NULL,
                    reload_pending INTEGER NOT NULL,
                    user_agent_initiated INTEGER NOT NULL DEFAULT 0,
                    directive_state_namespace_id INTEGER NOT NULL DEFAULT 0,
                    directive_state_local_id INTEGER NOT NULL DEFAULT 0,
                    directive_state_value TEXT,
                    held_local_file_content INTEGER NOT NULL DEFAULT 0
                );

                CREATE TABLE IF NOT EXISTS SessionPolicyContainers (
                    id INTEGER PRIMARY KEY,
                    history_id INTEGER NOT NULL,
                    entry_ordinal INTEGER NOT NULL,
                    referrer_policy INTEGER NOT NULL,
                    embedder_policy_value INTEGER NOT NULL,
                    embedder_policy_report_only_value INTEGER NOT NULL,
                    embedder_policy_reporting_endpoint TEXT NOT NULL,
                    embedder_policy_report_only_reporting_endpoint TEXT NOT NULL,
                    force_load_at_top INTEGER NOT NULL DEFAULT 0,
                    insecure_requests_policy INTEGER NOT NULL DEFAULT 0,
                    FOREIGN KEY (history_id, entry_ordinal) REFERENCES SessionEntries(history_id, entry_ordinal) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS SessionCspPolicies (
                    id INTEGER PRIMARY KEY,
                    container_id INTEGER NOT NULL REFERENCES SessionPolicyContainers(id) ON DELETE CASCADE,
                    policy_ordinal INTEGER NOT NULL,
                    disposition INTEGER NOT NULL,
                    source INTEGER NOT NULL,
                    self_origin_kind INTEGER NOT NULL,
                    self_origin_nonce BLOB,
                    self_origin_scheme TEXT,
                    self_origin_host TEXT,
                    self_origin_port INTEGER,
                    self_origin_domain TEXT,
                    pre_parsed_policy_string TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS SessionCspDirectives (
                    id INTEGER PRIMARY KEY,
                    policy_id INTEGER NOT NULL REFERENCES SessionCspPolicies(id) ON DELETE CASCADE,
                    directive_ordinal INTEGER NOT NULL,
                    name TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS SessionCspDirectiveValues (
                    directive_id INTEGER NOT NULL REFERENCES SessionCspDirectives(id) ON DELETE CASCADE,
                    value_ordinal INTEGER NOT NULL,
                    value TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS SessionUpgradeInsecureNavigations (
                    container_id INTEGER NOT NULL REFERENCES SessionPolicyContainers(id) ON DELETE CASCADE,
                    tuple_ordinal INTEGER NOT NULL,
                    host TEXT NOT NULL,
                    port INTEGER
                );

                CREATE UNIQUE INDEX IF NOT EXISTS SessionUsedStepsByTabIndex
                ON SessionUsedSteps(tab_id, step_ordinal);

                CREATE INDEX IF NOT EXISTS SessionHistoriesByTabIndex
                ON SessionHistories(tab_id);

                CREATE UNIQUE INDEX IF NOT EXISTS SessionNestedHistoriesByParentIndex
                ON SessionNestedHistories(parent_history_id, parent_entry_ordinal, nested_ordinal);

                CREATE UNIQUE INDEX IF NOT EXISTS SessionEntriesByHistoryIndex
                ON SessionEntries(history_id, entry_ordinal);

                CREATE UNIQUE INDEX IF NOT EXISTS SessionPolicyContainersByHistoryIndex
                ON SessionPolicyContainers(history_id, entry_ordinal);

                CREATE UNIQUE INDEX IF NOT EXISTS SessionCspPoliciesByContainerIndex
                ON SessionCspPolicies(container_id, policy_ordinal);

                CREATE UNIQUE INDEX IF NOT EXISTS SessionCspDirectivesByPolicyIndex
                ON SessionCspDirectives(policy_id, directive_ordinal);

                CREATE UNIQUE INDEX IF NOT EXISTS SessionCspDirectiveValuesByDirectiveIndex
                ON SessionCspDirectiveValues(directive_id, value_ordinal);

                CREATE UNIQUE INDEX IF NOT EXISTS SessionUpgradeInsecureNavigationsByContainerIndex
                ON SessionUpgradeInsecureNavigations(container_id, tuple_ordinal);
            )#"sv,
        },
    });
    return database.migrate("TabHistories"sv, migrations);
}

OwnPtr<TabHistories> TabHistories::open()
{
    if (WebView::Application::browser_options().disable_sql_database == WebView::DisableSQLDatabase::Yes)
        return {};
    auto opened = [&]() -> ErrorOr<NonnullOwnPtr<TabHistories>> {
        // Deleting a tab's row deletes its history, through the foreign keys.
        auto database = TRY(Database::Database::create(WebView::Application::profile().paths().data, "lazybird-tab-histories"sv, { .foreign_keys = Database::Database::ForeignKeys::Yes }));
        if (TRY(migrate_schema(database)) != Database::MigrationOutcome::Success)
            return Error::from_string_literal("The database is of a newer version");
        auto snapshot_statements = TRY(Ladybird::prepare_session_history_snapshot_statements(database));
        Statements statements {
            .upsert_tab = TRY(database->prepare_statement("INSERT INTO SessionTabs (id, current_used_step_index) VALUES (:id, :current_used_step_index) ON CONFLICT (id) DO UPDATE SET current_used_step_index = excluded.current_used_step_index;"sv)),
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
