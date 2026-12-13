use serde_json::{Value, json};
use std::{io::Write, path::Path};

#[path = "../native_backend.rs"]
mod native;

pub(crate) const ID: &str = "dev.alcomd.tools-fixture";

pub(crate) fn declarations() -> Value {
    let text = json!({"type":"string","minLength":1,"maxLength":128});
    let revision = json!({"type":"integer","minimum":1});
    let mut tools = vec![];
    let mut declare = |name: &str, properties: Value| {
        let required = properties
            .as_object()
            .expect("fields")
            .keys()
            .collect::<Vec<_>>();
        tools.push(json!({"name":name,"title":name,"description":format!("Native test {name}"),
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "outputSchema":{"type":"object"}}));
    };
    declare("echo", json!({"text":text}));
    declare("projects", json!({}));
    declare("job", json!({}));
    declare("project", json!({"project_id":text}));
    declare("operation", json!({"operation_id":text}));
    declare(
        "plan_remove",
        json!({"project_id":text,"package_id":text,"expected_revision":revision}),
    );
    for name in [
        "apply",
        "apply_twice",
        "bad_after_apply",
        "crash_after_apply",
        "apply_pair",
    ] {
        let mut fields = json!({"plan_id":text,"expected_revision":revision,"confirm":{"type":"boolean","enum":[true]}});
        if name == "apply_pair" {
            fields["second_plan_id"] = text.clone();
        }
        declare(name, fields);
    }
    declare("crash", json!({}));
    json!({"version":1,"tools":tools})
}

pub(crate) fn package(path: &Path, terms: bool) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/alcomd-testing/fixtures/m8/mcp_backend.rs");
    let mut manifest = json!({
        "schema":1,"id":ID,"api":1,"version":"1.0.0","displayName":"Disposable tool provider",
        "description":"Tools for isolated tests.",
        "localizations":{"zh-Hant-TW":{"displayName":"測試工具","description":"測試用工具。"}},
        "author":{"name":"Test publisher","email":"test@example.test"},"license":"MIT",
        "mcp":{"tools":"mcp/tools.json"},"cli":{"commands":"cli/commands.json"}
    });
    if terms {
        manifest["installation_terms"] =
            json!({"title":"Fixture terms","text":"Use only in isolated tests."});
    }
    write_package(path, &source, manifest, declarations(), None);
}

pub(crate) fn write_package(
    path: &Path,
    source: &Path,
    mut manifest: Value,
    mcp: Value,
    pages: Option<Value>,
) {
    let binary = native::build_backend(source);
    let target = if cfg!(windows) {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        "macos-aarch64"
    } else {
        "linux-x86_64"
    };
    let program = format!("bin/{target}/test-backend{}", std::env::consts::EXE_SUFFIX);
    manifest["backend"] = json!({"mode":"on_demand","targets":{(target):program}});
    let cli = json!({"version":1,"commands":mcp["tools"]});
    let mut files = vec![("mcp/tools.json", mcp), ("cli/commands.json", cli)];
    if let Some(pages) = pages {
        manifest["ui"] = json!({"pages":"ui/pages.json"});
        files.push(("ui/pages.json", pages));
    }
    files.push(("package.json", manifest));
    let mut archive = zip::ZipWriter::new(std::fs::File::create(path).expect("test package"));
    for (name, data) in files {
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .expect("entry");
        serde_json::to_writer(&mut archive, &data).expect("fixture JSON");
    }
    archive
        .start_file(program, zip::write::SimpleFileOptions::default())
        .expect("backend");
    archive
        .write_all(&std::fs::read(binary).expect("fixture binary"))
        .expect("write backend");
    archive.finish().expect("finish fixture");
}
