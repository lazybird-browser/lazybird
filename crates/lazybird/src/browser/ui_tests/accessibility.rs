use gpui::{
    TestAppContext,
    accesskit::{Affine, Live, Node, NodeId, Role, TreeUpdate},
};

use super::BrowserTest;
use crate::{
    engine::{
        AccessibilityBounds, AccessibilityNode, AccessibilityTreeUpdate, Command, EngineEvent,
        TabId,
    },
    page_accessibility::node_id,
};

fn page_node(id: i64, role: &str, name: &str, children: &[i64]) -> AccessibilityNode {
    AccessibilityNode {
        id,
        role: role.into(),
        name: name.into(),
        children: children.to_vec(),
        row_span: 1,
        column_span: 1,
        ..Default::default()
    }
}

/// A document with a heading, a button and a text field.
fn page_tree() -> AccessibilityTreeUpdate {
    let mut heading = page_node(2, "heading", "Welcome", &[3]);
    heading.heading_level = Some(1);
    heading.bounds = Some(AccessibilityBounds {
        x: 8.,
        y: 20.,
        width: 300.,
        height: 40.,
    });
    let mut field = page_node(5, "textbox", "Name", &[]);
    field.states.editable = true;
    AccessibilityTreeUpdate {
        whole_tree: true,
        root: 1,
        nodes: vec![
            page_node(1, "document", "Example", &[2, 4, 5]),
            heading,
            page_node(3, "text leaf", "Welcome", &[]),
            page_node(4, "button", "Go", &[]),
            field,
        ],
        removed: vec![],
    }
}

fn node(tree: &TreeUpdate, id: NodeId) -> Option<&Node> {
    tree.nodes
        .iter()
        .find(|(node_id, _)| *node_id == id)
        .map(|(_, node)| node)
}

fn document(tree: &TreeUpdate) -> &Node {
    tree.nodes
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.role() == Role::Document)
        .expect("the page's document is in the window's tree")
}

/// A screen reader reads the window, and the engine sent the active tab's tree.
fn reading(cx: &mut TestAppContext) -> (BrowserTest, TabId) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.start_screen_reader();
    test.send(EngineEvent::AccessibilityTree(tab, page_tree()));
    (test, tab)
}

#[gpui::test]
fn a_window_manager_gets_the_location_bar_without_the_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.start_window_manager();

    let tree = test.accessibility_tree();
    let has = |role| tree.nodes.iter().any(|(_, node)| node.role() == role);
    assert!(has(Role::TextInput));
    assert!(!has(Role::Document));
    assert!(
        !test
            .commands()
            .iter()
            .any(|command| matches!(command, Command::RequestAccessibilityTree(_)))
    );
}

#[gpui::test]
fn the_browser_asks_for_the_tree_only_for_a_screen_reader(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tabs = test.tabs();
    test.frame(tabs[1], 400, 300);
    assert!(
        !test
            .commands()
            .iter()
            .any(|command| matches!(command, Command::RequestAccessibilityTree(_)))
    );

    test.start_screen_reader();
    assert_eq!(
        test.commands()
            .into_iter()
            .filter(|command| matches!(command, Command::RequestAccessibilityTree(_)))
            .collect::<Vec<_>>(),
        vec![Command::RequestAccessibilityTree(tabs[1])]
    );

    // A tab that shows later gets its tree when it shows.
    test.update(|browser, window, cx| browser.activate_tab(tabs[0], window, cx));
    assert!(
        test.commands()
            .contains(&Command::RequestAccessibilityTree(tabs[0]))
    );
}

#[gpui::test]
fn the_pages_nodes_are_in_the_windows_tree(cx: &mut TestAppContext) {
    let (mut test, tab) = reading(cx);
    let tree = test.accessibility_tree();

    let document = document(&tree);
    assert_eq!(document.label(), Some("Example"));
    assert_eq!(
        document.children(),
        &[node_id(tab, 2), node_id(tab, 4), node_id(tab, 5)]
    );

    let heading = node(&tree, node_id(tab, 2)).expect("the heading is in the tree");
    assert_eq!(heading.role(), Role::Heading);
    assert_eq!(heading.level(), Some(1));
    assert_eq!(heading.children(), &[node_id(tab, 3)]);
    assert_eq!(heading.transform(), Some(&Affine::translate((8., 20.))));
    let text = node(&tree, node_id(tab, 3)).expect("the heading's text is in the tree");
    assert_eq!(text.role(), Role::Label);
    assert_eq!(text.label(), Some("Welcome"));
    let button = node(&tree, node_id(tab, 4)).expect("the button is in the tree");
    assert_eq!(button.role(), Role::Button);
    assert_eq!(
        node(&tree, node_id(tab, 5)).map(Node::role),
        Some(Role::TextInput)
    );

    // The document places the page's CSS pixels where the page shows in the window.
    let page = test.find("page-document").expect("the page shows");
    let scale = f64::from(test.scale_factor());
    let transform = document.transform().expect("the document has a transform");
    assert_eq!(
        transform.as_coeffs(),
        [
            scale,
            0.,
            0.,
            scale,
            f64::from(page.origin.x.as_f32()) * scale,
            f64::from(page.origin.y.as_f32()) * scale
        ]
    );
}

#[gpui::test]
fn the_focused_node_is_the_windows_focus(cx: &mut TestAppContext) {
    let (mut test, tab) = reading(cx);
    test.click("page-document");
    test.send(EngineEvent::AccessibilityFocus { tab, node: 5 });

    let tree = test.accessibility_tree();
    let focused = node(&tree, tree.focus).expect("the focus is in the tree");
    assert_eq!(focused.role(), Role::TextInput);
    assert_eq!(focused.label(), Some("Name"));
    // It stays in its place in the page's tree.
    assert_eq!(
        document(&tree).children(),
        &[node_id(tab, 2), node_id(tab, 4), tree.focus]
    );

    // With the focus on the document, the document has the window's focus.
    test.send(EngineEvent::AccessibilityFocus { tab, node: 1 });
    let tree = test.accessibility_tree();
    assert_eq!(
        node(&tree, tree.focus).map(Node::role),
        Some(Role::Document)
    );
}

#[gpui::test]
fn a_change_to_the_page_changes_the_tree(cx: &mut TestAppContext) {
    let (mut test, tab) = reading(cx);
    test.send(EngineEvent::AccessibilityTree(
        tab,
        AccessibilityTreeUpdate {
            whole_tree: false,
            root: 1,
            nodes: vec![
                page_node(1, "document", "Example", &[2, 5]),
                page_node(3, "text leaf", "Hello", &[]),
            ],
            removed: vec![4],
        },
    ));

    let tree = test.accessibility_tree();
    assert!(node(&tree, node_id(tab, 4)).is_none());
    assert_eq!(
        document(&tree).children(),
        &[node_id(tab, 2), node_id(tab, 5)]
    );
    assert_eq!(
        node(&tree, node_id(tab, 3)).and_then(Node::label),
        Some("Hello")
    );
}

#[gpui::test]
fn a_live_region_is_announced(cx: &mut TestAppContext) {
    let (mut test, tab) = reading(cx);
    test.send(EngineEvent::AccessibilityAnnouncement {
        tab,
        text: "Saved".into(),
        assertive: false,
    });

    let tree = test.accessibility_tree();
    let (id, announcement) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Saved"))
        .expect("the announcement is in the tree");
    assert_eq!(announcement.live(), Some(Live::Polite));
    assert!(document(&tree).children().contains(id));
}

#[gpui::test]
fn the_tree_is_asked_for_again_after_the_tab_comes_back(cx: &mut TestAppContext) {
    let (mut test, tab) = reading(cx);
    test.commands();
    test.send(EngineEvent::TabDiscarded(tab));
    test.update(|browser, window, cx| browser.activate_tab(tab, window, cx));
    test.accessibility_tree();
    assert!(
        test.commands()
            .contains(&Command::RequestAccessibilityTree(tab))
    );
}
