//! Starts the shipped UI against a test-owned Core. See scripts/test-extension-desktop.mjs.
#![cfg(windows)]

// Use the same Tauri handler table and startup code. This integration target embeds
// the Common Controls v6 manifest required for an actual WebView2 window.
include!("../src/lib.rs");
use std::{env, fs, path::PathBuf};
use tauri::Listener;

#[test]
#[ignore = "requires the isolated desktop launcher, an interactive Windows session and a packaged frontend"]
fn native_extension_window() {
    let root = PathBuf::from(env::var_os("ALCOMD_TEST_EXTENSION_WINDOW").expect("test profile"))
        .canonicalize()
        .expect("isolated test directory");
    let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target")
        .canonicalize()
        .expect("workspace target");
    assert_eq!(root.parent(), Some(parent.as_path()));
    assert!(
        root.file_name()
            .expect("test profile name")
            .to_string_lossy()
            .starts_with("extension-desktop-")
    );
    let webview = root.join("webview");
    assert_eq!(
        PathBuf::from(env::var_os("WEBVIEW2_USER_DATA_FOLDER").expect("WebView2 profile"))
            .canonicalize()
            .expect("resolved WebView2 profile"),
        webview
    );
    assert!(root.join("core/state.db").is_file());
    fs::write(
        root.join("onboarding.json"),
        br#"{"completed":["finish"],"purpose":null,"pendingInstall":null}"#,
    )
    .expect("complete onboarding in the test profile");
    let mut context = tauri::generate_context!();
    context.config_mut().identifier = format!(
        "{}.fixture.{}",
        context.config().identifier,
        std::process::id()
    );
    for window in &mut context.config_mut().app.windows {
        window.data_directory = Some(webview.clone());
    }
    let evidence = root.join("result.json");
    let script = format!(
        "({})({});",
        include_str!("extension_desktop.js"),
        serde_json::to_string(&root).expect("test directory as a JSON string")
    );
    let probe = tauri::plugin::Builder::<tauri::Wry>::new("extension-desktop-test")
        .on_page_load(move |view, payload| {
            if view.label() != "main"
                || !matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
            {
                return;
            }
            println!("Loaded official GUI at {}", payload.url());
            assert_eq!(payload.url().host_str(), Some("tauri.localhost"));
            let app = view.app_handle().clone();
            let output = evidence.clone();
            view.app_handle()
                .once("extension-desktop-result", move |event| {
                    fs::write(output, event.payload()).expect("record desktop result");
                    app.exit(0);
                });
            view.eval(&script).expect("exercise packaged UI");
        })
        .build();
    let builder = tauri::Builder::default()
        .plugin(probe)
        .any_thread()
        .manage(crate::desktop_links::DesktopLinks::default())
        .manage(onboarding::FixtureProfile(root));
    crate::run_window(builder, context);
}
