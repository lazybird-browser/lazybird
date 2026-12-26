use super::*;

pub(super) unsafe extern "C" fn on_accessibility_tree(
    context: *mut c_void,
    tab: TabId,
    whole_tree: bool,
    root: i64,
    nodes: *const sys::LbAccessibilityNode,
    node_count: usize,
    removed: *const i64,
    removed_count: usize,
) {
    // SAFETY: The engine calls back with its context, and with `node_count` nodes and `removed_count` IDs that are valid
    // for the call.
    let (shared, nodes, removed) = unsafe {
        (
            shared(context),
            slice_or_empty(nodes, node_count),
            slice_or_empty(removed, removed_count),
        )
    };
    let nodes = nodes
        .iter()
        // SAFETY: As above. Each node's strings and child IDs are valid for the call.
        .map(|node| unsafe { accessibility_node(node) })
        .collect();
    shared.send(EngineEvent::AccessibilityTree(
        tab,
        AccessibilityTreeUpdate {
            whole_tree,
            root,
            nodes,
            removed: removed.to_vec(),
        },
    ));
}

/// # Safety
///
/// The node's strings and child IDs must be valid.
pub(super) unsafe fn accessibility_node(node: &sys::LbAccessibilityNode) -> AccessibilityNode {
    let string = |string: sys::LbString| {
        // SAFETY: The caller passes valid strings.
        unsafe { lb_string(string) }.unwrap_or_default()
    };
    let tristate = |state: u8| match state {
        sys::LB_ACCESSIBILITY_TRISTATE_OFF => Some(Tristate::Off),
        sys::LB_ACCESSIBILITY_TRISTATE_ON => Some(Tristate::On),
        sys::LB_ACCESSIBILITY_TRISTATE_MIXED => Some(Tristate::Mixed),
        _ => None,
    };
    let positive = |value: i32| u32::try_from(value).ok().filter(|value| *value > 0);
    let index = |value: i32| u32::try_from(value).ok();
    let has = |bit: u32| node.states & bit != 0;
    AccessibilityNode {
        id: node.id,
        // SAFETY: The caller passes valid child IDs.
        children: unsafe { slice_or_empty(node.child_ids, node.child_count) }.to_vec(),
        role: string(node.role),
        name: string(node.name),
        description: string(node.description),
        value: string(node.value),
        url: string(node.url),
        keybinding: string(node.keybinding),
        bounds: (node.x != 0 || node.y != 0 || node.width != 0 || node.height != 0).then(|| {
            AccessibilityBounds {
                x: node.x.into(),
                y: node.y.into(),
                width: node.width.into(),
                height: node.height.into(),
            }
        }),
        states: AccessibilityStates {
            disabled: has(sys::LB_ACCESSIBILITY_DISABLED),
            selected: has(sys::LB_ACCESSIBILITY_SELECTED),
            editable: has(sys::LB_ACCESSIBILITY_EDITABLE),
            multi_line: has(sys::LB_ACCESSIBILITY_MULTI_LINE),
            password: has(sys::LB_ACCESSIBILITY_PASSWORD),
            read_only: has(sys::LB_ACCESSIBILITY_READ_ONLY),
            required: has(sys::LB_ACCESSIBILITY_REQUIRED),
            invalid: has(sys::LB_ACCESSIBILITY_INVALID),
            multi_selectable: has(sys::LB_ACCESSIBILITY_MULTI_SELECTABLE),
            visited: has(sys::LB_ACCESSIBILITY_VISITED),
            has_click_listener: has(sys::LB_ACCESSIBILITY_HAS_CLICK_LISTENER),
        },
        checked: tristate(node.checked),
        expanded: tristate(node.expanded).map(|state| state != Tristate::Off),
        pressed: tristate(node.pressed),
        heading_level: positive(node.heading_level),
        hierarchical_level: positive(node.hierarchical_level),
        numeric_value: node.has_numeric_value.then_some(node.numeric_value),
        minimum_value: node.has_minimum_value.then_some(node.minimum_value),
        maximum_value: node.has_maximum_value.then_some(node.maximum_value),
        value_step: node.has_value_step.then_some(node.value_step),
        table_row_count: index(node.table_row_count),
        table_column_count: index(node.table_column_count),
        table_row_index: index(node.table_row_index),
        cell_column_index: index(node.cell_column_index),
        row_span: positive(node.row_span).unwrap_or(1),
        column_span: positive(node.column_span).unwrap_or(1),
    }
}

pub(super) unsafe extern "C" fn on_accessibility_focus(
    context: *mut c_void,
    tab: TabId,
    node: i64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::AccessibilityFocus { tab, node });
}

pub(super) unsafe extern "C" fn on_accessibility_announcement(
    context: *mut c_void,
    tab: TabId,
    text: sys::LbString,
    assertive: bool,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call.
    let (shared, text) = unsafe { (shared(context), lb_string(text)) };
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return;
    };
    shared.send(EngineEvent::AccessibilityAnnouncement {
        tab,
        text,
        assertive,
    });
}
