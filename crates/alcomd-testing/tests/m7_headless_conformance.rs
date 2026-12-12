//! Protocol conformance only. This fixture neither instantiates a browser nor depends on a GUI.
use alcomd_protocol::PageNode;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[test]
fn each_control_preserves_values_labels_and_order() {
    fn visit(nodes: &[PageNode], ids: &mut BTreeSet<String>, actions: &mut Vec<String>) {
        for node in nodes {
            let object = serde_json::to_value(node).expect("valid fixture");
            assert!(ids.insert(object["id"].as_str().expect("text").to_owned()));
            match node {
                PageNode::Section { children, .. } | PageNode::Form { children, .. } => {
                    visit(children, ids, actions)
                }
                PageNode::Button {
                    action, disabled, ..
                } => {
                    if !disabled {
                        actions.push(action.clone());
                    }
                }
                PageNode::Table {
                    columns,
                    rows,
                    previous_action,
                    next_action,
                    ..
                } => {
                    assert!(rows.iter().all(|r| r.len() == columns.len()));
                    actions.extend(
                        [previous_action, next_action]
                            .into_iter()
                            .flatten()
                            .cloned(),
                    );
                }
                PageNode::Progress { value, .. } => {
                    assert!(value.is_none_or(|v| (0.0..=1.0).contains(&v)))
                }
                PageNode::Input { label, .. }
                | PageNode::File { label, .. }
                | PageNode::Detail { label, .. }
                | PageNode::Checkbox { label, .. } => assert!(!label.is_empty()),
                PageNode::Text { text, .. } | PageNode::Error { text, .. } => {
                    assert!(!text.is_empty())
                }
            }
        }
    }
    let source: Value = serde_json::from_str(include_str!("../fixtures/m7/extension-page.json"))
        .expect("valid fixture");
    let nodes: Vec<PageNode> = serde_json::from_value(source.clone()).expect("valid fixture");
    let mut actions = Vec::new();
    let mut ids = BTreeSet::new();
    visit(&nodes, &mut ids, &mut actions);
    assert_eq!(actions, ["save", "next"]);
    assert_eq!(ids.len(), 13);
    assert_eq!(serde_json::to_value(nodes).expect("valid fixture"), source);
}
#[test]
fn cross_gui_contract_fails_closed_on_an_unknown_node_or_wrong_type() {
    for invalid in [
        json!({"type":"browser","id":"a","url":"https://example.test"}),
        json!({"type":"text","id":"a","text":42}),
        json!({"type":"checkbox","id":"a","label":"Choose","checked":"false"}),
        json!({"type":"button","id":"a","label":"Open","action":"open","onClick":"arbitrary"}),
        json!({"type":"file","id":"a","label":"Choose","value":null}),
        json!({"type":"table","id":"a","columns":["Heading"],"rows":[[42]]}),
    ] {
        assert!(serde_json::from_value::<PageNode>(invalid).is_err());
    }
}
