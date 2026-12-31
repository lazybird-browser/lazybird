//! A page's accessibility tree, as Ladybird reports it, in GPUI's AccessKit tree. Assistive technology then reads the
//! page as part of the window, after the toolbar.
//!
//! The element around the page is the tree's root, the document. GPUI makes a node for each element with a role, and
//! lets an element add nodes of its own, which it makes children of the element. The root adds every node of the page
//! that way, then sets each node's children itself, which GPUI keeps.
//!
//! GPUI reports as focused only an element: the one that holds the keyboard focus, or a descendant of it that claims
//! the focus with `aria_active_descendant`. So the page's focused node is an element inside the root, whose node the
//! root puts where the node is in the page's tree.
//!
//! Each node's bounds are relative to its nearest ancestor that has bounds, as Ladybird reports them: a node's
//! `transform` moves its descendants with it. So a node changes only when the page changes it, and stays converted.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use gpui::{
    Div, FocusHandle, IntoElement, ParentElement as _, Styled as _,
    accesskit::{self, Action, ActionData, Affine, Live, NodeId, Rect, Role, Toggled},
    div,
    prelude::*,
};

use crate::engine::{
    AccessibilityAction, AccessibilityNode, AccessibilityTreeUpdate, Engine, TabId, Tristate,
};

/// Whether something reads the pages, when a program has turned on the window's accessibility. More than screen readers
/// do that, such as window managers and the touch keyboard of Windows. GPUI takes every node again on each draw, so a
/// long page then blocks the main thread, and scrolling with it, for people who use none.
/// https://github.com/zed-industries/gpui/pull/1013
#[cfg(target_os = "macos")]
pub fn pages_are_read() -> bool {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

    unsafe {
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        msg_send![&*workspace, isVoiceOverEnabled] || msg_send![&*workspace, isSwitchControlEnabled]
    }
}

#[cfg(not(target_os = "macos"))]
pub fn pages_are_read() -> bool {
    !cfg!(target_os = "windows")
}

/// The accessibility tree of a tab's page, once the browser asked for it.
#[derive(Default)]
pub struct PageAccessibility {
    root: Option<i64>,
    nodes: HashMap<i64, PageNode>,
    /// `None` while the root has the focus.
    focus: Option<i64>,
    announcement: Option<Announcement>,
    next_announcement: u64,
}

struct PageNode {
    data: AccessibilityNode,
    accessible: accesskit::Node,
}

struct Announcement {
    serial: u64,
    text: String,
    assertive: bool,
}

impl PageAccessibility {
    pub fn update(&mut self, tab: TabId, update: AccessibilityTreeUpdate) {
        if update.whole_tree {
            self.nodes.clear();
        } else if self.nodes.is_empty() {
            // A change to a tree that this doesn't hold yet. The whole tree comes first.
            return;
        }
        for id in &update.removed {
            self.nodes.remove(id);
        }
        self.root = Some(update.root);
        for data in update.nodes {
            let accessible = accessible_node(tab, &data);
            self.nodes.insert(data.id, PageNode { data, accessible });
        }
        if self
            .focus
            .is_some_and(|focus| !self.nodes.contains_key(&focus))
        {
            self.focus = None;
        }
    }

    pub fn set_focus(&mut self, node: i64) {
        self.focus = (Some(node) != self.root).then_some(node);
    }

    /// Assistive technology announces a node that is new and live. So each announcement is a new node.
    pub fn announce(&mut self, text: String, assertive: bool) {
        self.next_announcement += 1;
        self.announcement = Some(Announcement {
            serial: self.next_announcement,
            text,
            assertive,
        });
    }

    pub fn node(&self, id: i64) -> Option<&AccessibilityNode> {
        self.nodes.get(&id).map(|node| &node.data)
    }

    pub fn focus(&self) -> Option<i64> {
        self.focus
    }

    /// The page's nodes, the root first and each node before its children.
    pub fn nodes_in_tree_order(&self) -> Vec<&AccessibilityNode> {
        let mut nodes = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<i64> = self.root.into_iter().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = self.node(id) else {
                continue;
            };
            nodes.push(node);
            stack.extend(node.children.iter().rev());
        }
        nodes
    }
}

/// The AccessKit ID of a node of a tab's page. GPUI derives its own IDs from a hash of the element's ID, so these
/// differ from them in practice, and from those of another tab's page.
pub fn node_id(tab: TabId, node: i64) -> NodeId {
    let mut hasher = DefaultHasher::new();
    ("lazybird page", tab, node).hash(&mut hasher);
    NodeId(hasher.finish())
}

fn announcement_id(tab: TabId, serial: u64) -> NodeId {
    let mut hasher = DefaultHasher::new();
    ("lazybird page announcement", tab, serial).hash(&mut hasher);
    NodeId(hasher.finish())
}

/// The page with its accessibility tree. `css_scale` is the physical pixels of the window to a CSS pixel of the page:
/// the window's scale factor times the page's zoom.
///
/// `page` itself becomes the document. If an element inside the document tracked the same focus without a node of its
/// own, as a native view's element does, GPUI would log on every frame that the focus has no node.
pub fn accessible_page(
    page: Div,
    tab: TabId,
    tree: Option<Rc<RefCell<PageAccessibility>>>,
    focus_handle: &FocusHandle,
    engine: Engine,
    css_scale: f64,
) -> impl IntoElement {
    let Some(tree) = tree else {
        return page.id("page-document").size_full();
    };
    let focused = {
        let tree = tree.borrow();
        tree.focus
            .and_then(|focus| tree.nodes.get(&focus))
            .map(|node| {
                let mut accessible = node.accessible.clone();
                // AccessKit leaves a generic node out of the tree, and GPUI doesn't take it as an element's role.
                if accessible.role() == Role::GenericContainer {
                    accessible.set_role(Role::Group);
                }
                (node.data.id, accessible)
            })
    };
    // The element of the focused node tells the root its AccessKit ID, which GPUI chooses.
    let focused_element_id = Rc::new(Cell::new(None));
    page.id("page-document")
        .debug_selector(|| "page-document".into())
        .size_full()
        .relative()
        .role(Role::Document)
        .track_focus(focus_handle)
        .when_some(focused, |this, (focus, node)| {
            this.child(
                div()
                    .id(("page-accessibility-focus", focus as u64))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_0()
                    .role(node.role())
                    .aria_active_descendant()
                    .a11y_synthetic_children(move |builder| *builder.parent_node() = node),
            )
        })
        .a11y_synthetic_children({
            let tree = tree.clone();
            let focused_element_id = focused_element_id.clone();
            move |builder| {
                let page_bounds = builder.parent_node().bounds().unwrap_or_default();
                let tree = tree.borrow();
                // The only child with a role is the focused node's element.
                let focused_element = tree
                    .focus
                    .and_then(|_| builder.parent_node().children().first().copied());
                focused_element_id.set(focused_element);
                build_tree(&tree, tab, builder, page_bounds, css_scale, focused_element);
            }
        })
        .child(action_listeners(tab, tree, engine, focused_element_id))
}

fn build_tree(
    tree: &PageAccessibility,
    tab: TabId,
    builder: &mut gpui::A11ySubtreeBuilder,
    page_bounds: Rect,
    css_scale: f64,
    focused_element: Option<NodeId>,
) {
    let Some(root) = tree.root.and_then(|root| tree.nodes.get(&root)) else {
        return;
    };
    let focus = tree.focus.filter(|_| focused_element.is_some());
    let children = |node: &PageNode| -> Vec<NodeId> {
        node.data
            .children
            .iter()
            .map(|&child| match focused_element {
                Some(element) if Some(child) == focus => element,
                _ => node_id(tab, child),
            })
            .collect()
    };

    // Only the nodes that the root reaches, since AccessKit takes no node without a parent.
    let mut reached_focus = false;
    let mut stack: Vec<i64> = root.data.children.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = tree.nodes.get(&id) else {
            continue;
        };
        stack.extend(node.data.children.iter().rev());
        if Some(id) == focus {
            reached_focus = true;
            continue;
        }
        let accessible = if focus.is_some_and(|focus| node.data.children.contains(&focus)) {
            let mut accessible = node.accessible.clone();
            accessible.set_children(children(node));
            accessible
        } else {
            node.accessible.clone()
        };
        builder.push_child(node_id(tab, id), accessible);
    }

    let mut root_children = children(root);
    if let Some(element) = focused_element
        && !reached_focus
    {
        root_children.push(element);
    }
    if let Some(announcement) = &tree.announcement {
        let id = announcement_id(tab, announcement.serial);
        let mut node = accesskit::Node::new(Role::Label);
        node.set_label(announcement.text.as_str());
        node.set_live(if announcement.assertive {
            Live::Assertive
        } else {
            Live::Polite
        });
        if builder.push_child(id, node) {
            root_children.push(id);
        }
    }

    // GPUI made the root's node with the element's bounds, in physical pixels of the window. The page's nodes are in CSS
    // pixels relative to the root, which the root's transform turns into the window's.
    let mut node = root.accessible.clone();
    let root_origin = root
        .data
        .bounds
        .map_or((0., 0.), |bounds| (bounds.x, bounds.y));
    node.set_transform(
        Affine::translate((page_bounds.x0, page_bounds.y0))
            * Affine::scale(css_scale)
            * Affine::translate(root_origin),
    );
    // The page's part in view, rather than the whole document.
    node.set_bounds(Rect::from_origin_size(
        (-root_origin.0, -root_origin.1),
        (
            page_bounds.width() / css_scale,
            page_bounds.height() / css_scale,
        ),
    ));
    node.set_children(root_children);
    node.clear_actions();
    *builder.parent_node() = node;
}

/// A screen reader's actions on the page's nodes go to the engine.
fn action_listeners(
    tab: TabId,
    tree: Rc<RefCell<PageAccessibility>>,
    engine: Engine,
    focused_element_id: Rc<Cell<Option<NodeId>>>,
) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            if !window.is_a11y_active() {
                return;
            }
            let nodes = tree.borrow();
            let focused_element = focused_element_id.get();
            for node in nodes.nodes.values() {
                let page_node = node.data.id;
                let id = match (focused_element, nodes.focus) {
                    (Some(element), Some(focus)) if focus == page_node => element,
                    _ if Some(page_node) == nodes.root => continue,
                    _ => node_id(tab, page_node),
                };
                for action in ACTIONS {
                    if !node.accessible.supports_action(action) {
                        continue;
                    }
                    let engine = engine.clone();
                    let tree = tree.clone();
                    window.on_a11y_action(id, action, move |action_data, _, _| {
                        let command = tree
                            .borrow()
                            .node(page_node)
                            .and_then(|node| engine_action(action, action_data, node));
                        if let Some(command) = command {
                            engine.accessibility_action(tab, page_node, command);
                        }
                    });
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0()
}

/// Every action that `supported_actions` can give.
const ACTIONS: [Action; 7] = [
    Action::ScrollIntoView,
    Action::Click,
    Action::Focus,
    Action::SetValue,
    Action::ReplaceSelectedText,
    Action::Increment,
    Action::Decrement,
];

pub fn accessible_node(tab: TabId, data: &AccessibilityNode) -> accesskit::Node {
    let role = role(data);
    let mut node = accesskit::Node::new(role);
    if let Some(bounds) = data.bounds {
        node.set_transform(Affine::translate((bounds.x, bounds.y)));
        node.set_bounds(Rect::new(0., 0., bounds.width, bounds.height));
    }
    node.set_children(
        data.children
            .iter()
            .map(|&child| node_id(tab, child))
            .collect::<Vec<_>>(),
    );
    if !data.name.is_empty() {
        node.set_label(data.name.as_str());
    }
    if !data.description.is_empty() {
        node.set_description(data.description.as_str());
    }
    if !data.value.is_empty() {
        node.set_value(data.value.as_str());
    }
    if !data.url.is_empty() {
        node.set_url(data.url.as_str());
    }
    if !data.keybinding.is_empty() {
        node.set_keyboard_shortcut(data.keybinding.as_str());
    }
    let states = &data.states;
    if states.disabled {
        node.set_disabled();
    }
    if states.read_only {
        node.set_read_only();
    }
    if states.required {
        node.set_required();
    }
    if states.invalid {
        node.set_invalid(accesskit::Invalid::True);
    }
    if states.multi_selectable {
        node.set_multiselectable();
    }
    if states.visited {
        node.set_visited();
    }
    if states.selected || is_selectable(role) {
        node.set_selected(states.selected);
    }
    if let Some(toggled) = data.checked.or(data.pressed) {
        node.set_toggled(match toggled {
            Tristate::Off => Toggled::False,
            Tristate::On => Toggled::True,
            Tristate::Mixed => Toggled::Mixed,
        });
    }
    if let Some(expanded) = data.expanded {
        node.set_expanded(expanded);
    }
    if let Some(level) = data.heading_level.or(data.hierarchical_level) {
        node.set_level(level as usize);
    }
    if let Some(value) = data.numeric_value {
        node.set_numeric_value(value);
    }
    if let Some(value) = data.minimum_value {
        node.set_min_numeric_value(value);
    }
    if let Some(value) = data.maximum_value {
        node.set_max_numeric_value(value);
    }
    if let Some(value) = data.value_step {
        node.set_numeric_value_step(value);
    }
    if let Some(count) = data.table_row_count {
        node.set_row_count(count as usize);
    }
    if let Some(count) = data.table_column_count {
        node.set_column_count(count as usize);
    }
    if let Some(index) = data.table_row_index {
        node.set_row_index(index as usize);
    }
    if let Some(index) = data.cell_column_index {
        node.set_column_index(index as usize);
        node.set_row_span(data.row_span as usize);
        node.set_column_span(data.column_span as usize);
    }
    for action in supported_actions(data) {
        node.add_action(action);
    }
    node
}

fn is_selectable(role: Role) -> bool {
    matches!(
        role,
        Role::ListBoxOption | Role::Tab | Role::TreeItem | Role::Row | Role::GridCell
    )
}

/// Ladybird's ARIA role as AccessKit's. A role that AccessKit has no match for groups its children.
pub fn role(data: &AccessibilityNode) -> Role {
    match data.role.as_str() {
        "document" => Role::Document,
        "text leaf" => Role::Label,
        "alert" => Role::Alert,
        "alertdialog" => Role::AlertDialog,
        "application" => Role::Application,
        "article" => Role::Article,
        "banner" => Role::Banner,
        "blockquote" => Role::Blockquote,
        "button" => Role::Button,
        "caption" => Role::Caption,
        "cell" => Role::Cell,
        "checkbox" => Role::CheckBox,
        "code" => Role::Code,
        "columnheader" => Role::ColumnHeader,
        "combobox" if data.states.editable => Role::EditableComboBox,
        "combobox" | "select" => Role::ComboBox,
        "complementary" => Role::Complementary,
        "contentinfo" => Role::ContentInfo,
        "definition" => Role::Definition,
        "deletion" => Role::ContentDeletion,
        "dialog" => Role::Dialog,
        "emphasis" => Role::Emphasis,
        "feed" => Role::Feed,
        "figure" => Role::Figure,
        "form" => Role::Form,
        "graphics-document" => Role::GraphicsDocument,
        "graphics-object" => Role::GraphicsObject,
        "graphics-symbol" => Role::GraphicsSymbol,
        "grid" => Role::Grid,
        "gridcell" => Role::GridCell,
        "group" => Role::Group,
        "heading" => Role::Heading,
        "iframe" => Role::Iframe,
        "image" | "img" => Role::Image,
        "insertion" => Role::ContentInsertion,
        "link" => Role::Link,
        "list" | "directory" => Role::List,
        "listbox" => Role::ListBox,
        "listitem" => Role::ListItem,
        "log" => Role::Log,
        "main" => Role::Main,
        "mark" => Role::Mark,
        "marquee" => Role::Marquee,
        "math" => Role::Math,
        "menu" => Role::Menu,
        "menubar" => Role::MenuBar,
        "menuitem" => Role::MenuItem,
        "menuitemcheckbox" => Role::MenuItemCheckBox,
        "menuitemradio" => Role::MenuItemRadio,
        "meter" => Role::Meter,
        "navigation" => Role::Navigation,
        "note" => Role::Note,
        "option" => Role::ListBoxOption,
        "paragraph" => Role::Paragraph,
        "progressbar" => Role::ProgressIndicator,
        "radio" => Role::RadioButton,
        "radiogroup" => Role::RadioGroup,
        "region" => Role::Region,
        "row" => Role::Row,
        "rowgroup" => Role::RowGroup,
        "rowheader" => Role::RowHeader,
        "scrollbar" => Role::ScrollBar,
        "search" => Role::Search,
        "searchbox" => Role::SearchInput,
        "section" => Role::Section,
        "sectionfooter" => Role::SectionFooter,
        "sectionheader" | "sectionhead" => Role::SectionHeader,
        "separator" => Role::Splitter,
        "slider" => Role::Slider,
        "spinbutton" => Role::SpinButton,
        "status" => Role::Status,
        "strong" => Role::Strong,
        "suggestion" => Role::Suggestion,
        "switch" => Role::Switch,
        "tab" => Role::Tab,
        "table" => Role::Table,
        "tablist" => Role::TabList,
        "tabpanel" => Role::TabPanel,
        "term" => Role::Term,
        "textbox" if data.states.password => Role::PasswordInput,
        "textbox" if data.states.multi_line => Role::MultilineTextInput,
        "textbox" => Role::TextInput,
        "time" => Role::Time,
        "timer" => Role::Timer,
        "toolbar" => Role::Toolbar,
        "tooltip" => Role::Tooltip,
        "tree" => Role::Tree,
        "treegrid" => Role::TreeGrid,
        "treeitem" => Role::TreeItem,
        _ if data.states.editable => Role::TextInput,
        // AccessKit leaves a generic node out of the tree, and then nothing could press it.
        _ if data.states.has_click_listener => Role::Group,
        _ => Role::GenericContainer,
    }
}

fn is_text_field(data: &AccessibilityNode) -> bool {
    data.states.editable && !data.states.read_only && !data.states.disabled
}

fn is_range(role: Role) -> bool {
    matches!(role, Role::Slider | Role::SpinButton)
}

/// What a screen reader can do to the node.
pub fn supported_actions(data: &AccessibilityNode) -> Vec<Action> {
    let role = role(data);
    let mut actions = Vec::new();
    if data.bounds.is_some() {
        actions.push(Action::ScrollIntoView);
    }
    if data.states.disabled {
        return actions;
    }
    let pressable = matches!(
        role,
        Role::Button
            | Role::Link
            | Role::CheckBox
            | Role::RadioButton
            | Role::Switch
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::Tab
            | Role::ListBoxOption
            | Role::TreeItem
            | Role::ComboBox
    ) || data.expanded.is_some()
        || data.pressed.is_some();
    if pressable || data.states.has_click_listener {
        actions.push(Action::Click);
    }
    if pressable || is_text_field(data) || is_range(role) {
        actions.push(Action::Focus);
    }
    if is_text_field(data) {
        actions.extend([Action::SetValue, Action::ReplaceSelectedText]);
    }
    if is_range(role) && data.numeric_value.is_some() {
        actions.extend([Action::SetValue, Action::Increment, Action::Decrement]);
    }
    actions
}

/// The engine's action for a screen reader's action on the node, if the engine has one.
pub fn engine_action(
    action: Action,
    data: Option<&ActionData>,
    node: &AccessibilityNode,
) -> Option<AccessibilityAction> {
    let step = |direction: f64| {
        let value = node.numeric_value?;
        let step = node.value_step.filter(|step| *step > 0.).unwrap_or(1.);
        let mut stepped = value + direction * step;
        if let Some(minimum) = node.minimum_value {
            stepped = stepped.max(minimum);
        }
        if let Some(maximum) = node.maximum_value {
            stepped = stepped.min(maximum);
        }
        Some(AccessibilityAction::SetValue(stepped))
    };
    match (action, data) {
        (Action::Click, _) => Some(AccessibilityAction::Press),
        (Action::Focus, _) => Some(AccessibilityAction::Focus),
        (Action::ScrollIntoView, _) => Some(AccessibilityAction::ScrollIntoView),
        (Action::SetValue, Some(ActionData::NumericValue(value))) => {
            Some(AccessibilityAction::SetValue(*value))
        }
        (Action::SetValue, Some(ActionData::Value(text))) if is_text_field(node) => {
            Some(AccessibilityAction::SetText(text.to_string()))
        }
        (Action::SetValue, Some(ActionData::Value(text))) => {
            text.trim().parse().ok().map(AccessibilityAction::SetValue)
        }
        (Action::ReplaceSelectedText, Some(ActionData::Value(text))) => {
            Some(AccessibilityAction::ReplaceSelectedText(text.to_string()))
        }
        (Action::Increment, _) => step(1.),
        (Action::Decrement, _) => step(-1.),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{AccessibilityBounds, AccessibilityStates};

    fn node(role: &str) -> AccessibilityNode {
        AccessibilityNode {
            id: 1,
            role: role.into(),
            row_span: 1,
            column_span: 1,
            ..Default::default()
        }
    }

    #[test]
    fn roles_follow_the_aria_role_and_the_states() {
        assert_eq!(role(&node("heading")), Role::Heading);
        assert_eq!(role(&node("text leaf")), Role::Label);
        assert_eq!(role(&node("generic")), Role::GenericContainer);
        assert_eq!(role(&node("none")), Role::GenericContainer);
        let mut field = node("textbox");
        assert_eq!(role(&field), Role::TextInput);
        field.states.multi_line = true;
        assert_eq!(role(&field), Role::MultilineTextInput);
        field.states.password = true;
        assert_eq!(role(&field), Role::PasswordInput);
        let mut editable = node("generic");
        editable.states.editable = true;
        assert_eq!(role(&editable), Role::TextInput);
    }

    #[test]
    fn a_node_carries_its_states() {
        let mut checkbox = node("checkbox");
        checkbox.name = "Agree".into();
        checkbox.checked = Some(Tristate::Mixed);
        checkbox.states = AccessibilityStates {
            required: true,
            ..Default::default()
        };
        checkbox.bounds = Some(AccessibilityBounds {
            x: 10.,
            y: 20.,
            width: 30.,
            height: 40.,
        });
        checkbox.children = vec![2];
        let accessible = accessible_node(7, &checkbox);
        assert_eq!(accessible.role(), Role::CheckBox);
        assert_eq!(accessible.label(), Some("Agree"));
        assert_eq!(accessible.toggled(), Some(Toggled::Mixed));
        assert!(accessible.is_required());
        assert_eq!(accessible.bounds(), Some(Rect::new(0., 0., 30., 40.)));
        assert_eq!(accessible.transform(), Some(&Affine::translate((10., 20.))));
        assert_eq!(accessible.children(), &[node_id(7, 2)]);
        assert!(accessible.supports_action(Action::Click));
        assert!(accessible.supports_action(Action::Focus));
        assert!(!accessible.supports_action(Action::SetValue));

        let mut heading = node("heading");
        heading.heading_level = Some(2);
        let accessible = accessible_node(7, &heading);
        assert_eq!(accessible.level(), Some(2));
        assert!(!accessible.supports_action(Action::Click));
        assert!(!accessible.supports_action(Action::Focus));
    }

    #[test]
    fn a_disabled_node_can_only_scroll_into_view() {
        let mut button = node("button");
        button.states.disabled = true;
        assert!(supported_actions(&button).is_empty());
        button.bounds = Some(AccessibilityBounds::default());
        assert_eq!(supported_actions(&button), vec![Action::ScrollIntoView]);
    }

    #[test]
    fn a_node_that_a_script_makes_clickable_can_be_pressed() {
        let mut node = node("generic");
        assert_eq!(role(&node), Role::GenericContainer);
        assert!(supported_actions(&node).is_empty());
        node.states.has_click_listener = true;
        assert_eq!(role(&node), Role::Group);
        assert_eq!(supported_actions(&node), vec![Action::Click]);

        node.role = "paragraph".into();
        assert_eq!(role(&node), Role::Paragraph);
        assert_eq!(supported_actions(&node), vec![Action::Click]);
        node.states.disabled = true;
        assert!(supported_actions(&node).is_empty());
    }

    #[test]
    fn actions_become_the_engines() {
        let button = node("button");
        assert_eq!(
            engine_action(Action::Click, None, &button),
            Some(AccessibilityAction::Press)
        );
        assert_eq!(
            engine_action(Action::Focus, None, &button),
            Some(AccessibilityAction::Focus)
        );

        let mut field = node("textbox");
        field.states.editable = true;
        assert_eq!(
            engine_action(
                Action::SetValue,
                Some(&ActionData::Value("hello".into())),
                &field
            ),
            Some(AccessibilityAction::SetText("hello".into()))
        );
        assert_eq!(
            engine_action(
                Action::ReplaceSelectedText,
                Some(&ActionData::Value("hi".into())),
                &field
            ),
            Some(AccessibilityAction::ReplaceSelectedText("hi".into()))
        );
        field.states.read_only = true;
        assert_eq!(
            engine_action(
                Action::SetValue,
                Some(&ActionData::Value("hello".into())),
                &field
            ),
            None
        );

        let mut slider = node("slider");
        slider.numeric_value = Some(5.);
        slider.maximum_value = Some(6.);
        slider.value_step = Some(2.);
        assert_eq!(
            engine_action(Action::Increment, None, &slider),
            Some(AccessibilityAction::SetValue(6.))
        );
        assert_eq!(
            engine_action(Action::Decrement, None, &slider),
            Some(AccessibilityAction::SetValue(3.))
        );
        assert_eq!(
            engine_action(
                Action::SetValue,
                Some(&ActionData::NumericValue(1.)),
                &slider
            ),
            Some(AccessibilityAction::SetValue(1.))
        );
    }

    #[test]
    fn a_change_applies_only_to_a_tree_held() {
        let mut tree = PageAccessibility::default();
        let mut root = node("document");
        root.children = vec![2];
        let mut text = node("text leaf");
        text.id = 2;
        text.name = "Hello".into();
        let change = AccessibilityTreeUpdate {
            whole_tree: false,
            root: 1,
            nodes: vec![text.clone()],
            removed: vec![],
        };
        tree.update(1, change.clone());
        assert!(tree.nodes.is_empty());

        tree.update(
            1,
            AccessibilityTreeUpdate {
                whole_tree: true,
                root: 1,
                nodes: vec![root.clone(), text.clone()],
                removed: vec![],
            },
        );
        tree.set_focus(2);
        assert_eq!(tree.focus(), Some(2));
        tree.set_focus(1);
        assert_eq!(tree.focus(), None);

        root.children = vec![];
        tree.set_focus(2);
        tree.update(
            1,
            AccessibilityTreeUpdate {
                whole_tree: false,
                root: 1,
                nodes: vec![root],
                removed: vec![2],
            },
        );
        assert!(tree.node(2).is_none());
        assert_eq!(tree.focus(), None);
        assert_eq!(tree.nodes_in_tree_order().len(), 1);
    }
}
