use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};
use uuid::Uuid;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .expect("absolute fixture parent")
            .join(format!("alcomd-v3-synthetic-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("source/config")).expect("synthetic source");
        Self(root)
    }

    fn source(&self) -> PathBuf {
        self.0.join("source")
    }
    fn bundle(&self) -> PathBuf {
        self.0.join("staged bundle")
    }
    fn write(&self, name: &str, value: &Value) {
        fs::write(
            self.source().join(name),
            serde_json::to_vec(value).expect("synthetic JSON"),
        )
        .expect("synthetic profile item");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn product_importer_exposes_only_manual_selection() {
    for command in [
        "inventory",
        "export",
        "preview-mcp-client",
        "patch-mcp-client",
        "rollback-mcp-client",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_alcomd-importer"))
            .arg(command)
            .output()
            .expect("run product importer");
        assert!(!output.status.success(), "unexpected {command} command");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("unrecognized subcommand"),
            "product importer did not reject {command} at the command boundary"
        );
    }
}

#[test]
fn published_v3_select_previews_only_additive_resources() {
    let fixture = Fixture::new();
    let package = fixture.0.join("synthetic package");
    fs::create_dir(&package).expect("synthetic package directory");
    fixture.write(
        "settings.json",
        &json!({
            "userRepos": [
                {"localPath": "", "url": "https://example.org/public.json", "headers": {}},
                {"localPath": "", "url": "https://example.org/private.json", "headers": {"Authorization": "synthetic-secret"}}
            ],
            "userPackageFolders": [package],
            "defaultProjectPath": fixture.0.join("must-not-import")
        }),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_alcomd-importer"))
        .args([
            "select",
            "--source",
            "alcomd3",
            "--category",
            "resources",
            "--source-root",
        ])
        .arg(fixture.source())
        .output()
        .expect("preview published v3 resources");
    assert!(output.status.success(), "{:?}", output.stderr);
    let preview: Value = serde_json::from_slice(&output.stdout).expect("preview JSON");
    assert_eq!(preview["repositories"], 1);
    assert_eq!(preview["localPackages"], 1);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("synthetic-secret"));
    for category in ["settings", "theme"] {
        let rejected = Command::new(env!("CARGO_BIN_EXE_alcomd-importer"))
            .args([
                "select",
                "--source",
                "alcomd3",
                "--category",
                category,
                "--source-root",
            ])
            .arg(fixture.source())
            .output()
            .expect("reject nonadditive v3 category");
        assert!(!rejected.status.success());
    }
}

#[test]
fn published_v3_select_previews_project_without_settings() {
    let fixture = Fixture::new();
    let project = fixture.0.join("synthetic project");
    fs::create_dir(&project).expect("synthetic project directory");
    fixture.write(
        "settings.json",
        &json!({
            "userProjects": [project],
            "defaultProjectPath": fixture.0.join("excluded default directory")
        }),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_alcomd-importer"))
        .args([
            "select",
            "--source",
            "alcomd3",
            "--category",
            "projects",
            "--source-root",
        ])
        .arg(fixture.source())
        .output()
        .expect("preview published v3 projects");
    assert!(output.status.success(), "{:?}", output.stderr);
    let preview: Value = serde_json::from_slice(&output.stdout).expect("preview JSON");
    assert_eq!(preview["projects"], 1);
    assert_eq!(preview["unityInstallations"], 0);
    assert!(preview.get("defaultProjectPath").is_none());
}

#[test]
fn vrc_get_select_reads_default_vcc_data_root() {
    let fixture = Fixture::new();
    let root = fixture.0.join("VRChatCreatorCompanion");
    fs::create_dir(&root).expect("shared default data root");
    fs::write(
        root.join("settings.json"),
        serde_json::to_vec(&json!({
            "userRepos": [
                {"localPath":"", "url":"https://example.org/alcom.json", "headers":{}},
                {"localPath":"", "url":"https://example.org/private.json", "headers":{"Authorization":"synthetic-secret"}}
            ],
            "userPackageFolders": []
        }))
        .expect("synthetic settings"),
    )
    .expect("write synthetic settings");
    let output = Command::new(env!("CARGO_BIN_EXE_alcomd-importer"))
        .args([
            "select",
            "--source",
            "vrc-get",
            "--category",
            "resources",
            "--source-root",
        ])
        .arg(&root)
        .output()
        .expect("preview vrc-get resources");
    assert!(output.status.success(), "{:?}", output.stderr);
    let preview: Value = serde_json::from_slice(&output.stdout).expect("preview JSON");
    assert_eq!(preview["repositories"], 1);
    assert_eq!(preview["localPackages"], 0);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("synthetic-secret"));
    for category in ["settings", "theme"] {
        let rejected = Command::new(env!("CARGO_BIN_EXE_alcomd-importer"))
            .args([
                "select",
                "--source",
                "vrc-get",
                "--category",
                category,
                "--source-root",
            ])
            .arg(&root)
            .output()
            .expect("reject vrc-get settings or theme selection");
        assert!(!rejected.status.success());
    }
}

#[test]
fn standalone_select_previews_only_confirmed_legacy_inputs() {
    let f = Fixture::new();
    let project = f.0.join("selected project");
    let editor = f.0.join("selected editor");
    f.write(
        "settings.json",
        &json!({"userProjects":[project], "unityEditors":[editor], "userRepos": false}),
    );
    fs::create_dir(f.source().join("vrc-get")).expect("legacy GUI directory");
    f.write(
        "vrc-get/gui-config.json",
        &json!({"theme":"system","mcpHttpToken":"synthetic-unselected-secret"}),
    );
    f.write("vrc-get/theme-config.json", &json!({"theme":"dark"}));
    fs::create_dir(f.source().join("vrc-get/templates")).expect("legacy templates directory");
    let template_path = "vrc-get/templates/confirmed.alcomtemplate";
    let legacy_template = json!({
        "$type": "com.anatawa12.vrc-get.custom-template",
        "formatVersion": "1.0",
        "displayName": "Confirmed legacy template",
        "id": "dev.example.confirmed",
        "base": "com.anatawa12.vrc-get.blank",
        "unityVersion": "2022.3.22"
    });
    f.write(template_path, &legacy_template);
    let execute = |source, category: &str| {
        Command::new(env!("CARGO_BIN_EXE_alcomd-importer"))
            .args([
                "select",
                "--source",
                source,
                "--category",
                category,
                "--source-root",
            ])
            .arg(f.source())
            .output()
            .expect("isolated preview process")
    };
    let vcc = execute("vcc", "projects");
    assert!(vcc.status.success());
    let first: Value = serde_json::from_slice(&vcc.stdout).expect("selection plan");
    assert_eq!(first["projects"], 1);
    assert_eq!(first["unityInstallations"], 1);
    assert_eq!(first["planDigest"].as_str().expect("digest").len(), 64);
    assert_eq!(execute("vcc", "projects").stdout, vcc.stdout);
    assert!(!String::from_utf8_lossy(&vcc.stdout).contains("selected project"));
    let alcom = execute("alcom", "projects");
    assert!(alcom.status.success());
    let alcom_plan: Value = serde_json::from_slice(&alcom.stdout).expect("ALCOM plan");
    assert_ne!(alcom_plan["planDigest"], first["planDigest"]);
    let vrc_get = execute("vrc-get", "projects");
    assert!(vrc_get.status.success());
    let vrc_get_plan: Value = serde_json::from_slice(&vrc_get.stdout).expect("vrc-get plan");
    assert_eq!(vrc_get_plan["projects"], 1);
    assert_ne!(vrc_get_plan["planDigest"], alcom_plan["planDigest"]);
    assert!(execute("alcomd3-beta", "theme").status.success());
    let beta: Value =
        serde_json::from_slice(&execute("alcomd3-beta", "theme").stdout).expect("Beta theme plan");
    assert_eq!(beta["appearanceMode"], "dark");
    assert!(!execute("alcomd3-beta", "projects").status.success());
    assert!(!execute("vcc", "resources").status.success());
    for source in ["alcom", "vrc-get", "alcomd3-beta"] {
        let output = execute(source, "templates");
        assert!(output.status.success());
        let plan: Value = serde_json::from_slice(&output.stdout).expect("legacy template preview");
        assert_eq!(plan["templates"], 1);
        assert_eq!(plan["archives"], 0);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("Confirmed legacy template"));
    }
    let no_vcc_templates = execute("vcc", "templates");
    assert!(no_vcc_templates.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&no_vcc_templates.stdout).expect("VCC template preview")["templates"],
        0
    );
    assert_eq!(
        serde_json::from_slice::<Value>(
            &fs::read(f.source().join(template_path)).expect("original template")
        )
        .expect("original metadata"),
        legacy_template
    );
    assert!(!f.bundle().exists());
}
