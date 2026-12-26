/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/HashMap.h>
#include <AK/Utf16FlyString.h>

#include "Engine.h"
#include "LbString.h"
#include "View.h"

namespace Lazybird {

void View::install_accessibility_hooks()
{
    on_accessibility_tree_received = [this](u64 sequence, WebView::EncodedAccessibilityTree const& encoded_tree) {
        if (!m_accessibility_tree)
            return;
        auto nodes = encoded_tree.decode();
        if (nodes.is_error()) {
            dbgln("Unable to decode the accessibility tree: {}", nodes.error());
            return;
        }
        m_accessibility_whole_tree_pending = false;
        m_accessibility_tree->update_tree(nodes.release_value(), sequence);
        send_accessibility_tree();
    };

    on_accessibility_tree_changed = [this](u64 base_sequence, u64 sequence, WebView::EncodedAccessibilityTreeDelta const& encoded_delta) {
        if (!m_accessibility_tree || m_accessibility_whole_tree_pending)
            return;
        auto delta = encoded_delta.decode();
        auto removed_ids = delta.is_error() ? Optional<Vector<i64>> {} : m_accessibility_tree->apply_delta(delta.value(), base_sequence, sequence);
        if (!removed_ids.has_value()) {
            // The change doesn't fit the tree held, as after a process swap: start over from the whole tree, as Ladybird's
            // Qt UI does.
            m_accessibility_whole_tree_pending = true;
            request_accessibility_tree();
            return;
        }
        // The manager's copies, which it repaired where they didn't fit.
        Vector<WebView::AccessibilityNodeData const*> changed_nodes;
        changed_nodes.ensure_capacity(delta.value().changed_nodes.size());
        for (auto const& changed : delta.value().changed_nodes) {
            if (auto const* node = m_accessibility_tree->node(changed.id))
                changed_nodes.unchecked_append(node);
        }
        send_accessibility_nodes(false, changed_nodes, removed_ids.value());
        send_accessibility_focus();
    };

    on_accessibility_focus_changed = [this](i64 node_id) {
        if (!m_accessibility_tree || m_accessibility_tree->is_empty())
            return;
        m_accessibility_tree->set_focused_node(node_id);
        send_accessibility_focus();
    };
}

void View::send_accessibility_tree()
{
    if (!m_accessibility_tree) {
        m_accessibility_tree = make<WebView::AccessibilityTreeManager>();
        m_accessibility_tree->on_live_region_changed = [this](String text, String politeness) {
            auto const& callbacks = m_engine.callbacks();
            callbacks.accessibility_announcement(callbacks.context, m_tab_id, lb_string(text), politeness == "assertive"sv);
        };
    }
    if (m_accessibility_tree->is_empty()) {
        if (!m_accessibility_whole_tree_pending) {
            m_accessibility_whole_tree_pending = true;
            request_accessibility_tree();
        }
        return;
    }

    Vector<WebView::AccessibilityNodeData const*> nodes;
    Vector<i64> stack;
    stack.append(m_accessibility_tree->root_id());
    while (!stack.is_empty()) {
        auto const* node = m_accessibility_tree->node(stack.take_last());
        if (!node)
            continue;
        nodes.append(node);
        for (size_t i = node->child_ids.size(); i > 0; --i)
            stack.append(node->child_ids[i - 1]);
    }
    send_accessibility_nodes(true, nodes, {});
    m_reported_accessibility_focus.clear();
    send_accessibility_focus();
}

static u8 tristate(u8 ladybird_state)
{
    // Ladybird's CheckedState, ExpandedState and PressedState all have the order of LbAccessibilityTristate.
    return min<u8>(ladybird_state, LB_ACCESSIBILITY_TRISTATE_MIXED);
}

void View::send_accessibility_nodes(bool whole_tree, ReadonlySpan<WebView::AccessibilityNodeData const*> nodes, ReadonlySpan<i64> removed_ids)
{
    // A tree has few roles between its nodes, so each is converted once. All are in the map before the nodes point into
    // it, since a short string's characters are inside the map's entry, which a rehash moves.
    HashMap<Utf16FlyString, String> roles;
    for (auto const* node : nodes)
        roles.ensure(node->role, [&] { return node->role.view().to_utf8_but_should_be_ported_to_utf16(); });

    Vector<LbAccessibilityNode> shell_nodes;
    shell_nodes.ensure_capacity(nodes.size());
    for (auto const* node : nodes) {
        auto const& details = *node->details;
        u32 states = 0;
        auto set = [&](bool value, u32 bit) {
            if (value)
                states |= bit;
        };
        set(node->is_disabled, LB_ACCESSIBILITY_DISABLED);
        set(node->is_selected, LB_ACCESSIBILITY_SELECTED);
        set(node->is_editable, LB_ACCESSIBILITY_EDITABLE);
        set(node->is_multi_line, LB_ACCESSIBILITY_MULTI_LINE);
        set(node->is_password, LB_ACCESSIBILITY_PASSWORD);
        set(node->is_read_only, LB_ACCESSIBILITY_READ_ONLY);
        set(node->is_required, LB_ACCESSIBILITY_REQUIRED);
        set(node->is_invalid, LB_ACCESSIBILITY_INVALID);
        set(node->is_multi_selectable, LB_ACCESSIBILITY_MULTI_SELECTABLE);
        set(node->is_visited, LB_ACCESSIBILITY_VISITED);
        set(node->has_click_listener, LB_ACCESSIBILITY_HAS_CLICK_LISTENER);
        shell_nodes.unchecked_append(LbAccessibilityNode {
            .id = node->id,
            .parent_id = node->parent_id,
            .child_ids = node->child_ids.data(),
            .child_count = node->child_ids.size(),
            .role = lb_string(roles.find(node->role)->value),
            .name = lb_string(node->name),
            .description = lb_string(details.description),
            .value = lb_string(details.value),
            .url = lb_string(details.url),
            .keybinding = lb_string(details.keybinding),
            .x = node->bounds.x(),
            .y = node->bounds.y(),
            .width = node->bounds.width(),
            .height = node->bounds.height(),
            .states = states,
            .checked = tristate(to_underlying(node->checked_state)),
            .expanded = tristate(to_underlying(node->expanded_state)),
            .pressed = tristate(to_underlying(node->pressed_state)),
            .heading_level = node->heading_level,
            .hierarchical_level = node->hierarchical_level,
            .has_numeric_value = details.value_numeric.has_value(),
            .has_minimum_value = details.value_minimum.has_value(),
            .has_maximum_value = details.value_maximum.has_value(),
            .has_value_step = details.value_step.has_value(),
            .numeric_value = details.value_numeric.value_or(0),
            .minimum_value = details.value_minimum.value_or(0),
            .maximum_value = details.value_maximum.value_or(0),
            .value_step = details.value_step.value_or(0),
            .table_row_count = details.table_row_count,
            .table_column_count = details.table_column_count,
            .table_row_index = details.table_row_index,
            .cell_column_index = details.cell_column_index,
            .row_span = details.row_span,
            .column_span = details.column_span,
        });
    }
    auto const& callbacks = m_engine.callbacks();
    callbacks.accessibility_tree(callbacks.context, m_tab_id, whole_tree, m_accessibility_tree->root_id(), shell_nodes.data(), shell_nodes.size(), removed_ids.data(), removed_ids.size());
}

void View::send_accessibility_focus()
{
    // Ladybird reports no node when the focus is on the document itself.
    auto focus = m_accessibility_tree->focused_node_id().value_or(m_accessibility_tree->root_id());
    if (m_reported_accessibility_focus == focus)
        return;
    m_reported_accessibility_focus = focus;
    auto const& callbacks = m_engine.callbacks();
    callbacks.accessibility_focus(callbacks.context, m_tab_id, focus);
}

void View::do_accessibility_action(i64 node_id, LbAccessibilityAction action, WebView::AccessibilityActionValue value)
{
    auto name = [&] {
        switch (action) {
        case LB_ACCESSIBILITY_ACTION_PRESS:
            return "press"sv;
        case LB_ACCESSIBILITY_ACTION_FOCUS:
            return "focus"sv;
        case LB_ACCESSIBILITY_ACTION_SCROLL_INTO_VIEW:
            return "scroll_into_view"sv;
        case LB_ACCESSIBILITY_ACTION_SET_VALUE:
            return "set_value"sv;
        case LB_ACCESSIBILITY_ACTION_SET_TEXT:
            return "set_text"sv;
        case LB_ACCESSIBILITY_ACTION_REPLACE_SELECTED_TEXT:
            return "replace_selected_text"sv;
        case LB_ACCESSIBILITY_ACTION_SET_TEXT_SELECTION:
            return "set_text_selection"sv;
        }
        VERIFY_NOT_REACHED();
    }();
    perform_accessibility_action(node_id, MUST(String::from_utf8(name)), move(value));
}

}
