use serde_json::{Value, json};

use crate::support::{Browser, Pages};

const FORM: &str = r#"<!doctype html><title>form</title>
<h1>Welcome</h1>
<button onclick="document.title = 'pressed'">Go</button>
<input aria-label="Name">
<div id=star>Star</div>
<script>
document.getElementById('star').addEventListener('click', () => document.title = 'starred');
function addText() {
  const paragraph = document.createElement('p');
  paragraph.textContent = 'Added later';
  document.body.append(paragraph);
  return 'added';
}
</script>"#;

fn node<'a>(tree: &'a Value, role: &str, name: &str) -> Option<&'a Value> {
    tree["nodes"]
        .as_array()?
        .iter()
        .find(|node| node["role"] == role && node["name"] == name)
}

fn id_of(tree: &Value, role: &str, name: &str) -> i64 {
    node(tree, role, name)
        .and_then(|node| node["id"].as_i64())
        .unwrap_or_else(|| panic!("the tree has no {role} named {name:?}: {tree:#}"))
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_engine_sends_the_pages_accessibility_tree() {
    let pages = Pages::serve(&[("/form.html", FORM)]);
    let mut browser = Browser::start(&[pages.url("/form.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "form");

    let tree = browser.wait_for_accessibility("the page's tree", |tree| {
        node(tree, "heading", "Welcome").is_some()
    });
    assert_eq!(tree["nodes"][0]["role"], "document", "{tree:#}");
    assert!(node(&tree, "button", "Go").is_some(), "{tree:#}");
    assert!(node(&tree, "textbox", "Name").is_some(), "{tree:#}");

    // A press of the button reaches the page.
    let button = id_of(&tree, "button", "Go");
    browser.request(json!({ "op": "accessibility_action", "node": button, "action": "click" }));
    browser.wait_for_eval("document.title", json!("pressed"));

    // So does a press of an element that only a script makes clickable.
    let text = id_of(&tree, "text leaf", "Star");
    let star = tree["nodes"]
        .as_array()
        .and_then(|nodes| {
            nodes.iter().find(|node| {
                node["children"]
                    .as_array()
                    .is_some_and(|children| children.contains(&json!(text)))
            })
        })
        .unwrap_or_else(|| panic!("nothing holds the text: {tree:#}"));
    assert_eq!(star["role"], "generic");
    let star = &star["id"];
    browser.request(json!({ "op": "accessibility_action", "node": star, "action": "click" }));
    browser.wait_for_eval("document.title", json!("starred"));

    // The field takes the focus, and the engine reports it.
    let field = id_of(&tree, "textbox", "Name");
    browser.request(json!({ "op": "accessibility_action", "node": field, "action": "focus" }));
    browser.wait_for_eval(
        "document.activeElement.getAttribute('aria-label')",
        json!("Name"),
    );
    browser.wait_for_accessibility("the field's focus", |tree| tree["focus"] == field);

    // Text set as a screen reader sets it reaches the field.
    browser.request(json!({
        "op": "accessibility_action",
        "node": field,
        "action": "set_value",
        "value": "Ada",
    }));
    browser.wait_for_eval("document.querySelector('input').value", json!("Ada"));

    // A change to the page reaches the tree.
    browser.wait_for_eval("addText()", json!("added"));
    browser.wait_for_accessibility("the added text", |tree| {
        node(tree, "text leaf", "Added later").is_some()
    });
}
