use std::fs;
use std::path::PathBuf;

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

fn read_preview(root: PathBuf, source: &str, category: &str) -> anyhow::Result<Value> {
    let params =
        serde_json::from_value(json!({"sourceRoot":root,"source":source,"category":category}))?;
    Ok(serde_json::to_value(alcomd_sources::preview(params)?)?)
}

#[test]
fn preview_exposes_only_manual_selection() {
    for category in [
        "inventory",
        "export",
        "preview-mcp-client",
        "patch-mcp-client",
        "rollback-mcp-client",
    ] {
        assert!(
            serde_json::from_value::<alcomd_protocol::ImportCategory>(json!(category)).is_err()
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
    let output = read_preview(fixture.source(), "alcomd3", "resources");
    assert!(output.is_ok(), "{:?}", output);
    let preview: Value = output.as_ref().expect("typed preview").clone();
    assert_eq!(preview["repositories"], 1);
    assert_eq!(preview["localPackages"], 1);
    assert!(
        !output
            .as_ref()
            .expect("preview")
            .to_string()
            .contains("synthetic-secret")
    );
    for category in ["settings", "theme"] {
        let rejected = read_preview(fixture.source(), "alcomd3", category);
        assert!(rejected.is_err());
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
    let output = read_preview(fixture.source(), "alcomd3", "projects");
    assert!(output.is_ok(), "{:?}", output);
    let preview: Value = output.as_ref().expect("typed preview").clone();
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
    let output = read_preview(root.clone(), "vrc-get", "resources");
    assert!(output.is_ok(), "{:?}", output);
    let preview: Value = output.as_ref().expect("typed preview").clone();
    assert_eq!(preview["repositories"], 1);
    assert_eq!(preview["localPackages"], 0);
    assert!(
        !output
            .as_ref()
            .expect("preview")
            .to_string()
            .contains("synthetic-secret")
    );
    for category in ["settings", "theme"] {
        let rejected = read_preview(root.clone(), "vrc-get", category);
        assert!(rejected.is_err());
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
    let execute = |source, category: &str| read_preview(f.source(), source, category);
    let vcc = execute("vcc", "projects");
    assert!(vcc.is_ok());
    let first: Value = vcc.as_ref().expect("typed preview").clone();
    assert_eq!(first["projects"], 1);
    assert_eq!(first["unityInstallations"], 1);
    assert_eq!(first["planDigest"].as_str().expect("digest").len(), 64);
    assert_eq!(execute("vcc", "projects").expect("preview"), first);
    assert!(!first.to_string().contains("selected project"));
    let alcom = execute("alcom", "projects");
    assert!(alcom.is_ok());
    let alcom_plan: Value = alcom.as_ref().expect("typed preview").clone();
    assert_ne!(alcom_plan["planDigest"], first["planDigest"]);
    let vrc_get = execute("vrc-get", "projects");
    assert!(vrc_get.is_ok());
    let vrc_get_plan: Value = vrc_get.as_ref().expect("typed preview").clone();
    assert_eq!(vrc_get_plan["projects"], 1);
    assert_ne!(vrc_get_plan["planDigest"], alcom_plan["planDigest"]);
    assert!(execute("alcomd3-beta", "theme").is_ok());
    let beta: Value = execute("alcomd3-beta", "theme")
        .as_ref()
        .expect("typed preview")
        .clone();
    assert_eq!(beta["appearanceMode"], "dark");
    assert!(execute("alcomd3-beta", "projects").is_err());
    assert!(execute("vcc", "resources").is_err());
    for source in ["alcom", "vrc-get", "alcomd3-beta"] {
        let output = execute(source, "templates");
        assert!(output.is_ok());
        let plan: Value = output.as_ref().expect("typed preview").clone();
        assert_eq!(plan["templates"], 1);
        assert_eq!(plan["archives"], 0);
        assert!(
            !output
                .as_ref()
                .expect("preview")
                .to_string()
                .contains("Confirmed legacy template")
        );
    }
    let no_vcc_templates = execute("vcc", "templates");
    assert!(no_vcc_templates.is_ok());
    assert_eq!(
        no_vcc_templates.as_ref().expect("typed preview").clone()["templates"],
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
