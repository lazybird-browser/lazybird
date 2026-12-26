#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityTreeUpdate {
    /// `nodes` are the whole tree, in place of the one held. Otherwise, they are the nodes that are new or changed.
    pub whole_tree: bool,
    pub root: i64,
    pub nodes: Vec<AccessibilityNode>,
    /// The nodes no longer in the tree.
    pub removed: Vec<i64>,
}

/// A node of a page's accessibility tree, as Ladybird reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AccessibilityNode {
    pub id: i64,
    pub children: Vec<i64>,
    /// An ARIA role, such as `button`, or `text leaf` for text, or `document` for the root.
    pub role: String,
    pub name: String,
    pub description: String,
    pub value: String,
    pub url: String,
    pub keybinding: String,
    /// In CSS pixels, relative to the nearest ancestor that has bounds, and the root's to the viewport. `None` for a
    /// node without bounds.
    pub bounds: Option<AccessibilityBounds>,
    pub states: AccessibilityStates,
    pub checked: Option<Tristate>,
    pub expanded: Option<bool>,
    pub pressed: Option<Tristate>,
    pub heading_level: Option<u32>,
    pub hierarchical_level: Option<u32>,
    pub numeric_value: Option<f64>,
    pub minimum_value: Option<f64>,
    pub maximum_value: Option<f64>,
    pub value_step: Option<f64>,
    pub table_row_count: Option<u32>,
    pub table_column_count: Option<u32>,
    pub table_row_index: Option<u32>,
    pub cell_column_index: Option<u32>,
    pub row_span: u32,
    pub column_span: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AccessibilityBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AccessibilityStates {
    pub disabled: bool,
    pub selected: bool,
    pub editable: bool,
    pub multi_line: bool,
    pub password: bool,
    pub read_only: bool,
    pub required: bool,
    pub invalid: bool,
    pub multi_selectable: bool,
    pub visited: bool,
    /// A script listens for clicks on the node.
    pub has_click_listener: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tristate {
    Off,
    On,
    Mixed,
}

/// What [`Engine::accessibility_action`] does to a node of the page.
#[derive(Debug, Clone, PartialEq)]
pub enum AccessibilityAction {
    /// Clicks it.
    Press,
    /// Focuses it, or shows a focus ring on it when it can't take the focus.
    Focus,
    ScrollIntoView,
    /// Sets a slider.
    SetValue(f64),
    /// Replaces the text of a text field.
    SetText(String),
    ReplaceSelectedText(String),
}
