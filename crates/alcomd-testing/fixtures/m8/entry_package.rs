use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
pub(crate) const ID: &str = "dev.alcomd.tools-fixture";
pub(crate) fn declarations() -> Value {
    fn item(name: &str, uses: &[&str], properties: Value, required: &[&str]) -> Value {
        json!({"name":name,"title":name,"description":format!("Disposable test {name}"),"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},"outputSchema":{"type":"object"},"uses":uses})
    }
    let pid = json!({"type":"string","format":"uuid"});
    let mut items = vec![
        item(
            "echo",
            &[],
            json!({"text":{"type":"string","maxLength":128}}),
            &["text"],
        ),
        item("projects", &["projects.list"], json!({}), &[]),
        item(
            "project",
            &["projects.get"],
            json!({"project_id":pid}),
            &["project_id"],
        ),
        item(
            "unauthorized_read",
            &[],
            json!({"project_id":pid}),
            &["project_id"],
        ),
        item(
            "operation",
            &["operations.get"],
            json!({"operation_id":pid}),
            &["operation_id"],
        ),
        item("cancel", &["operations.cancel"], json!({}), &[]),
    ];
    for name in ["plan_remove", "plan_twice"] {
        items.push(item(name,&["packages.planUninstall"],json!({"project_id":pid,"expected_revision":{"type":"integer","minimum":1},"package_id":{"type":"string","minLength":1,"maxLength":128}}),&["project_id","expected_revision","package_id"]));
    }
    for name in [
        "apply",
        "bad_after_apply",
        "trap_after_apply",
        "loop_after_apply",
        "apply_twice",
    ] {
        items.push(item(name, &["packages.applyPlan"], json!({}), &[]));
    }
    json!({"version":1,"tools":items})
}
pub(crate) fn package_with_install_requirements(path: &Path, consent: bool) {
    let mut manifest = format!(
        "schema=1\nid=\"{ID}\"\nname=\"Disposable tool provider\"\nversion=\"1.0.0\"\napi=1\npublisher_name=\"ALCOMD test\"\nlicense=\"AGPL-3.0-only\"\n[entrypoints]\ncomponent=\"component/extension.wasm\"\n[cli]\ncommands=\"component/cli-commands.json\"\n[mcp]\ntools=\"component/mcp-tools.json\"\n[interfaces]\nrequired=[\"alcomd:extension/host-operations@1.0.0\"]\noptional=[]\n[permissions]\nrequired=[]\noptional=[\"operations.cancel\",\"operations.read\",\"packages.manage\",\"packages.read\",\"projects.read\",\"repositories.read\"]\n"
    );
    if consent {
        manifest = manifest
            .replace(
                "[permissions]\nrequired=[]",
                "[permissions]\nrequired=[\"projects.read\"]",
            )
            .replace(",\"projects.read\"", "");
        manifest.push_str("[installation_terms]\ntitle=\"Fixture terms\"\ntext=\"Use only disposable test data.\"\n");
    }
    let catalogue = serde_json::to_vec(&declarations()).expect("valid isolated Provider fixture");
    let component = include_bytes!("mcp-tools-provider-v1.wasm");
    let commands = serde_json::to_vec(&json!({"version":1,"commands":declarations()["tools"]}))
        .expect("CLI commands");
    let entries = [
        ("alcomd-extension.toml", manifest.as_bytes()),
        ("component/extension.wasm", component.as_slice()),
        ("component/mcp-tools.json", catalogue.as_slice()),
        ("component/cli-commands.json", commands.as_slice()),
    ];
    let mut zip =
        zip::ZipWriter::new(std::fs::File::create(path).expect("valid isolated Provider fixture"));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        zip.start_file(name, options)
            .expect("valid isolated Provider fixture");
        zip.write_all(bytes)
            .expect("valid isolated Provider fixture");
    }
    zip.finish().expect("valid isolated Provider fixture");
}
