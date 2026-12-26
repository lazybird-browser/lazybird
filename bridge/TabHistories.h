/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/NonnullOwnPtr.h>
#include <AK/NonnullRefPtr.h>
#include <AK/Optional.h>
#include <AK/Span.h>
#include <LibDatabase/Database.h>
#include <LibWebView/SessionHistory.h>
#include <UI/Qt/SessionHistorySnapshotStorage.h>

namespace Lazybird {

// The back and forward history of each tab of the session, in the profile's lazybird-tab-histories database, under the key that
// the shell gives the tab. The tables and the code that reads and writes them come from Ladybird's Qt UI.
class TabHistories {
public:
    AK_ALLOC_WITH_KMALLOC;

    // None when the profile keeps no databases, or the database can't be opened.
    static OwnPtr<TabHistories> open();

    Optional<WebView::SessionHistorySnapshot> load(u64 key);
    // A history that Ladybird can't store, such as one with a POST, is deleted. The tab then comes back at its URL.
    void store(u64 key, WebView::SessionHistorySnapshot const&);
    void keep_only(ReadonlySpan<u64> keys);

private:
    struct Statements {
        Database::StatementID upsert_tab;
        Database::StatementID select_tab;
        Database::StatementID delete_tab;
        Database::StatementID select_tab_keys;
    };

    TabHistories(NonnullRefPtr<Database::Database>, Ladybird::SessionHistorySnapshotStatements, Statements);

    void delete_tab(u64 key);

    NonnullRefPtr<Database::Database> m_database;
    Ladybird::SessionHistorySnapshotStatements m_snapshot_statements;
    Statements m_statements;
};

}
