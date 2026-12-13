//! The official front end supplies all widgets for v1 declarations.
#[test]
fn current_gui_covers_every_declared_widget_without_runtime_code() {
    let renderer = include_str!("../../../apps/alcomd-gui/src/ExtensionPage.tsx");
    let checker = include_str!("../../../apps/alcomd-gui/src/extension-pages.ts");
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/m7/extension-page.json"))
            .expect("valid fixture");
    for node in fixtures.as_array().expect("array") {
        let expected = format!("case {}:", node["type"]);
        assert!(renderer.contains(&expected), "renderer {expected}");
        assert!(checker.contains(&expected), "checker {expected}");
    }
    for control in [
        "extensionPagesOpen",
        "extensionPagesDispatch",
        "extensionPagesRefresh",
        "extensionPagesClose",
        "selectFile",
        "onDirtyChange",
    ] {
        assert!(renderer.contains(control), "{control}")
    }
    for dangerous in [
        "window.open(",
        "<iframe",
        "<webview",
        "dangerouslySetInnerHTML",
        "eval(",
        "new Function(",
    ] {
        assert!(!renderer.contains(dangerous));
        assert!(!checker.contains(dangerous));
    }
}
