#[path = "support/state.rs"]
mod state;

use alcomd_application::package_archive_limits::{
    MAX_ARCHIVE_BYTES, MAX_ENTRY_BYTES, MAX_EXPANSION_RATIO, MAX_TOTAL_UNCOMPRESSED_BYTES,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

const MANIFEST_SCHEMA: &str = include_str!("../../../specs/extensions/manifest-v1.schema.json");
const PACKAGE_PROFILE: &str = include_str!("../../../specs/extensions/package-profile-v1.json");
const ABI_MATRIX: &str = include_str!("../../../specs/extensions/abi-compatibility-v1.json");
const RUNTIME_LIMITS: &str = include_str!("../../../specs/extensions/runtime-limits-v1.json");
const RPC_SCHEMA: &str = include_str!("../../../specs/rpc/m6-extension-runtime.schema.json");
const HELLO_SCHEMA: &str = include_str!("../../../specs/rpc/system-hello.response.schema.json");
const ERROR_SCHEMA: &str = include_str!("../../../specs/rpc/rpc-error.schema.json");
const PERMISSIONS: &str = include_str!("../../../specs/extensions/permissions-v1.md");
const LIFECYCLE: &str = include_str!("../../../specs/extensions/lifecycle-v1.md");
const HOST_PROTOCOL: &str = include_str!("../../../specs/extensions/host-protocol-v1.md");
const ABI_SPEC: &str = include_str!("../../../specs/extensions/abi-v1.md");
const TYPES_WIT: &str = include_str!("../../../specs/extensions/wit/extension-v1/types.wit");
const PROJECTS_WIT: &str =
    include_str!("../../../specs/extensions/wit/extension-v1/host-projects.wit");
const DATA_WIT: &str = include_str!("../../../specs/extensions/wit/extension-v1/host-data.wit");
const LIFECYCLE_WIT: &str =
    include_str!("../../../specs/extensions/wit/extension-v1/guest-lifecycle.wit");
const UI_WIT: &str = include_str!("../../../specs/extensions/wit/extension-v1/guest-ui.wit");
const WORLD_WIT: &str = include_str!("../../../specs/extensions/wit/extension-v1/world.wit");
const VECTORS: &str = include_str!("../fixtures/m6/extension-contract-vectors.json");
const HOSTILE: &str = include_str!("../fixtures/m6/hostile-package-vectors.json");

#[test]
fn manifest_package_layout_and_digest_are_frozen() {
    let manifest: Value = serde_json::from_str(MANIFEST_SCHEMA).expect("Manifest Schema");
    let profile: Value = serde_json::from_str(PACKAGE_PROFILE).expect("package profile");
    let vectors: Value = serde_json::from_str(VECTORS).expect("contract vectors");

    assert_eq!(manifest["additionalProperties"], false);
    assert_eq!(manifest["properties"]["schema"]["const"], 1);
    assert_eq!(manifest["properties"]["api"]["const"], 1);
    assert!(
        manifest["required"]
            .as_array()
            .expect("required fields")
            .contains(&json!("displayName"))
    );
    assert!(manifest["properties"].get("name").is_none());
    assert_eq!(
        manifest["properties"]["localizations"]["$ref"],
        "#/$defs/localizations"
    );
    assert_eq!(
        manifest["properties"]["entrypoints"]["properties"]["component"]["const"],
        "component/extension.wasm"
    );
    assert_eq!(
        manifest["properties"]["ui"]["properties"]["protocol"]["const"],
        "portable-v1"
    );
    assert!(
        manifest["properties"]["entrypoints"]["properties"]
            .get("background_component")
            .is_none()
    );
    assert!(
        manifest["properties"]["entrypoints"]["properties"]
            .get("ui_entry")
            .is_none()
    );
    assert_eq!(profile["container"], "zip");
    assert_eq!(profile["zip64"], false);
    assert_eq!(profile["compressionMethods"], json!(["stored", "deflate"]));
    assert_eq!(
        profile["requiredRootEntries"],
        json!(["package.json", "component/extension.wasm"])
    );
    assert_eq!(
        profile["allowedRoots"],
        json!(["package.json", "LICENSE.md", "component/"])
    );
    assert_eq!(profile["limits"]["archiveBytes"], MAX_ARCHIVE_BYTES);
    assert_eq!(profile["limits"]["entries"], 1_024);
    assert_eq!(profile["limits"]["singleRegularFileBytes"], MAX_ENTRY_BYTES);
    assert_eq!(
        profile["limits"]["totalUncompressedBytes"],
        MAX_TOTAL_UNCOMPRESSED_BYTES
    );
    assert_eq!(profile["limits"]["pathDepth"], 16);
    assert_eq!(profile["limits"]["expansionRatio"], MAX_EXPANSION_RATIO);
    assert_eq!(manifest["properties"]["author"]["type"], "object");
    assert_eq!(
        manifest["properties"]["author"]["required"],
        json!(["name", "email"])
    );
    assert!(manifest["properties"].get("first_party").is_none());
    assert!(
        !manifest["required"]
            .as_array()
            .expect("required fields")
            .contains(&json!("license"))
    );
    assert!(
        manifest["properties"]["license"]["description"]
            .as_str()
            .expect("package condition")
            .contains("LICENSE.md")
    );
    let license = &manifest["properties"]["license"];
    assert_eq!(license["type"], "string");
    assert!(license.get("maxLength").is_none());
    assert!(profile["limits"].get("componentBytes").is_none());
    assert!(profile["limits"].get("manifestBytes").is_none());

    let digest = &vectors["canonicalDigest"];
    let mut entries = digest["entries"]
        .as_array()
        .expect("digest entries")
        .clone();
    entries.sort_by(|left, right| {
        left["path"]
            .as_str()
            .expect("left path")
            .as_bytes()
            .cmp(right["path"].as_str().expect("right path").as_bytes())
    });
    let mut hasher = Sha256::new();
    hasher.update(b"ALCOMD-EXT-CONTENT-SHA256-V1\0");
    for entry in entries {
        let path = entry["path"].as_str().expect("entry path").as_bytes();
        let content = if let Some(value) = entry.get("contentUtf8") {
            let text = value.as_str().expect("UTF-8 content");
            assert_eq!(
                serde_json::from_str::<Value>(text).expect("JSON manifest digest entry"),
                vectors["manifest"]
            );
            text.as_bytes().to_vec()
        } else {
            decode_hex(entry["contentHex"].as_str().expect("hex content"))
        };
        hasher.update(
            u32::try_from(path.len())
                .expect("path length")
                .to_le_bytes(),
        );
        hasher.update(path);
        hasher.update(
            u64::try_from(content.len())
                .expect("content length")
                .to_le_bytes(),
        );
        hasher.update(content);
    }
    assert_eq!(
        hex(&hasher.finalize()),
        digest["expectedSha256"].as_str().expect("expected digest")
    );
}

#[test]
fn hostile_archive_profile_has_each_frozen_negative_class() {
    let hostile: Value = serde_json::from_str(HOSTILE).expect("hostile vectors");
    let names = hostile["rejected"]
        .as_array()
        .expect("rejected cases")
        .iter()
        .map(|case| case["name"].as_str().expect("case name"))
        .collect::<Vec<_>>();
    for required in [
        "traversal",
        "absolute",
        "windows-device",
        "unc",
        "symlink",
        "reparse",
        "duplicate",
        "case-collision",
        "unicode-collision",
        "file-directory-collision",
        "special-entry",
        "unsupported-codec",
        "encrypted",
        "too-many-entries",
        "too-deep",
        "path-too-long",
        "ratio-too-large",
    ] {
        assert!(names.contains(&required), "missing hostile case {required}");
    }
}

#[test]
fn base_and_optional_ui_worlds_have_no_ambient_wasi() {
    let matrix: Value = serde_json::from_str(ABI_MATRIX).expect("ABI matrix");
    assert_eq!(matrix["abiMajor"], 1);
    assert_eq!(matrix["world"], "alcomd:extension/extension-v1@1.0.0");
    assert_eq!(matrix["ambientWasiImports"], json!([]));
    assert_eq!(
        matrix["exports"],
        json!(["alcomd:extension/guest-lifecycle@1.0.0"])
    );
    assert_eq!(
        matrix["optionalEntryExports"]["ui"],
        "alcomd:extension/guest-ui@1.0.0"
    );
    assert_eq!(
        matrix["preReleaseDirectRewrite"]["oldGuestCompatibilityRetained"],
        false
    );
    for breaking in [
        "record-field-add",
        "record-field-remove",
        "record-field-change",
        "variant-or-enum-semantic-change",
        "parameter-type-change",
        "result-type-change",
        "existing-required-import-change",
    ] {
        assert!(
            matrix["breakingChanges"]
                .as_array()
                .expect("breaking changes")
                .iter()
                .any(|value| value == breaking),
            "missing breaking rule {breaking}"
        );
    }
    assert!(WORLD_WIT.contains("world extension-v1"));
    assert!(WORLD_WIT.contains("import host-projects;"));
    assert!(WORLD_WIT.contains("import host-data;"));
    assert!(WORLD_WIT.contains("export guest-lifecycle;"));
    assert!(WORLD_WIT.contains("export guest-ui;"));
    assert!(UI_WIT.contains("open: func"));
    assert!(UI_WIT.contains("refresh: func"));
    assert!(UI_WIT.contains("dispatch: func"));
    assert!(UI_WIT.contains("close: func"));
    for wit in [
        TYPES_WIT,
        PROJECTS_WIT,
        DATA_WIT,
        LIFECYCLE_WIT,
        UI_WIT,
        WORLD_WIT,
    ] {
        assert!(wit.contains("package alcomd:extension@1.0.0;"));
        assert!(!wit.contains("wasi:"));
    }
    for denied in [
        "inherit_env",
        "inherit_args",
        "inherit_stdio",
        "inherit_network",
    ] {
        assert!(ABI_SPEC.contains(denied), "missing ambient deny {denied}");
    }
}

#[test]
fn lease_revocation_data_and_runtime_limits_are_exact() {
    let limits: Value = serde_json::from_str(RUNTIME_LIMITS).expect("runtime limits");
    let vectors: Value = serde_json::from_str(VECTORS).expect("contract vectors");
    assert_eq!(limits["hostProcessesPerEnabledExtensionId"], 1);
    assert_eq!(limits["activeComponentInstancesPerHost"], 1);
    assert_eq!(limits["linearMemoryBytes"], 67_108_864_u64);
    assert_eq!(limits["tableElements"], 10_000);
    assert_eq!(limits["concurrentGuestCalls"], 1);
    assert_eq!(limits["fuelPerGuestCall"], 10_000_000);
    assert_eq!(limits["epochTickMs"], 10);
    assert_eq!(limits["wallTimeoutMs"], 2_000);
    assert_eq!(limits["backgroundLeaseMs"], 60_000);
    assert_eq!(limits["crashLoop"]["threshold"], 3);
    assert_eq!(limits["crashLoop"]["windowMs"], 300_000);
    assert_eq!(limits["instructionPolicy"], "fuel-and-epoch");
    assert_eq!(
        vectors["lifecycle"]["legalComposite"],
        json!({"desired": "enabled", "quarantine": "quarantined", "runtime": "stopped"})
    );
    assert_eq!(vectors["lifecycle"]["crashEvidencePerExtension"], 16);
    assert_eq!(vectors["retainedData"]["owner"], json!(["ExtensionId"]));
    assert_eq!(vectors["retainedData"]["grantsRestoredOnReinstall"], false);
    assert!(LIFECYCLE.contains("grant revision durable update 是 revoke linearization point"));
    assert!(LIFECYCLE.contains("一个独立 `alcomd-extension-host` OS process"));
    assert!(HOST_PROTOCOL.contains("dedicated piped stdin/stdout"));
    assert!(HOST_PROTOCOL.contains("1-524,288 bytes"));
    assert!(HOST_PROTOCOL.contains("不得携带或覆盖 PrincipalId、ExtensionId"));
    assert!(PERMISSIONS.contains("扩展的`projects.read`只接受`Global/*`"));
    for permission in [
        "mcp.requests.read",
        "mcp.connections.read",
        "mcp.subscription-streams.read",
    ] {
        assert!(PERMISSIONS.contains(permission), "{permission}");
    }
}

#[test]
fn state_rpc_errors_and_publication_boundary_are_frozen() {
    let rpc: Value = serde_json::from_str(RPC_SCHEMA).expect("RPC contract");
    let hello: Value = serde_json::from_str(HELLO_SCHEMA).expect("hello Schema");
    let errors: Value = serde_json::from_str(ERROR_SCHEMA).expect("error Schema");
    let db = state::current();
    let operations = state::definition(&db, "table", "operations");
    assert!(operations.contains("'extensions.install', 'extensions.uninstall'"));
    let installed = state::definition(&db, "table", "extensions");
    assert!(
        installed.contains("desired_state IN ('installed_disabled', 'enabled', 'uninstalling')")
    );
    assert!(installed.contains("quarantine_state IN ('clear', 'quarantined')"));
    let crashes = state::definition(&db, "table", "extension_crashes");
    assert!(crashes.contains("sequence BETWEEN 1 AND 16"));
    assert!(crashes.contains("PRIMARY KEY (extension_id, sequence)"));
    let instances = state::definition(&db, "table", "extension_instances");
    assert!(instances.contains("bound_grant_revision INTEGER NOT NULL"));
    let grants = state::definition(&db, "table", "extension_grants");
    assert!(grants.contains("PRIMARY KEY(extension_id,permission_name,resource_kind,resource_id)"));
    let journal = state::definition(&db, "table", "extension_filesystem_journal");
    assert!(journal.contains("REFERENCES extension_plans(plan_id)"));
    let namespaces = state::definition(&db, "table", "extension_data_namespaces");
    assert!(namespaces.contains("extension_id TEXT PRIMARY KEY"));
    let data = state::definition(&db, "table", "extension_data_items");
    assert!(data.contains("REFERENCES extension_data_namespaces(extension_id)"));
    assert!(data.contains("PRIMARY KEY (extension_id, key)"));
    let plans = state::definition(&db, "table", "extension_plans");
    assert!(plans.contains("api_major = 1"));
    assert!(plans.contains("profile_version = 1"));
    assert!(
        plans.contains("'local_owner_selected', 'first_party_packaged', 'remote_extension_source'")
    );
    let plan_authority = state::definition(&db, "trigger", "extension_plans_immutable");
    for field in [
        "extension_id",
        "version",
        "api_major",
        "profile_version",
        "package_digest",
        "manifest_digest",
        "component_digest",
        "requested_permissions_json",
        "requested_interfaces_json",
        "source_kind",
        "source_locator",
        "source_identity",
        "remote_source_json",
        "installation_terms_json",
    ] {
        assert!(
            plan_authority.contains(&format!("OLD.{field}")),
            "mutable authority field {field}"
        );
        assert!(
            plan_authority.contains(&format!("NEW.{field}")),
            "mutable authority field {field}"
        );
    }
    assert_eq!(
        rpc["$defs"]["capability"]["enum"],
        json!([
            "extensions.lifecycle.v1",
            "extensions.remote-install.v1",
            "extensions.permissions.v1",
            "extensions.permissions.read.v1"
        ])
    );
    assert_eq!(
        rpc["$defs"]["methodName"]["enum"]
            .as_array()
            .expect("methods")
            .len(),
        13
    );
    for (method, result) in [
        ("extensions.list", "#/$defs/listResult"),
        ("extensions.get", "#/$defs/extensionResult"),
        (
            "extensions.permissions.list",
            "#/$defs/permissionsListResult",
        ),
        ("extensions.planInstall", "#/$defs/planResult"),
        ("extensions.inspectSource", "#/$defs/sourcePreview"),
        ("extensions.planInstallFromSource", "#/$defs/planResult"),
        ("extensions.applyInstall", "#/$defs/operationResult"),
        ("extensions.enable", "#/$defs/extensionResult"),
        ("extensions.disable", "#/$defs/extensionResult"),
        ("extensions.planUninstall", "#/$defs/planResult"),
        ("extensions.applyUninstall", "#/$defs/operationResult"),
        ("extensions.setGrant", "#/$defs/grantResult"),
        ("extensions.revokeGrant", "#/$defs/grantResult"),
    ] {
        assert_eq!(rpc["x-alcomd-method-results"][method], result, "{method}");
    }
    assert_eq!(
        rpc["x-alcomd-list-pagination"]["order"],
        "extensionId ascending"
    );
    assert_eq!(
        rpc["$defs"]["planRecord"]["properties"]["apiMajor"]["const"],
        1
    );
    assert_eq!(
        rpc["$defs"]["planRecord"]["properties"]["profileVersion"]["const"],
        1
    );
    assert_eq!(
        rpc["x-alcomd-method-permissions"]["extensions.permissions.list"],
        json!(["extensions.read"])
    );
    assert_eq!(rpc["$defs"]["permissionDeclarations"]["maxItems"], 64);
    assert_eq!(
        rpc["$defs"]["permissionDeclarations"]["items"]["maxLength"],
        128
    );
    assert_eq!(
        rpc["x-alcomd-permissions-pagination"]["order"],
        json!(["permission", "resourceKind", "resourceId"])
    );
    assert_eq!(
        rpc["x-alcomd-permissions-pagination"]["changedSnapshotError"],
        "revision_conflict"
    );
    assert_eq!(
        rpc["$defs"]["permissionsListResult"]["properties"]["grants"]["maxItems"],
        1_000
    );
    assert_eq!(
        rpc["$defs"]["listResult"]["properties"]["extensions"]["maxItems"],
        1_000
    );
    assert_eq!(
        rpc["$defs"]["listResult"]["properties"]["nextCursor"]["maxLength"],
        1_024
    );
    assert!(HOST_PROTOCOL.contains(
        "daemon -> Host：`bootstrap`、`invoke-export`、`cancel-call`、`capability-result`"
    ));
    assert!(HOST_PROTOCOL.contains("只使用 `callId`"));
    assert!(HOST_PROTOCOL.contains("必须恰好包含 bounded `result` 或 stable `error` 之一"));
    assert!(HOST_PROTOCOL.contains("两种 ID 不得互换"));
    assert_eq!(
        hello["properties"]["result"]["properties"]["extensionApi"]["properties"]["world"]["const"],
        "alcomd:extension/extension-v1@1.0.0"
    );
    for code in [
        "extension_manifest_invalid",
        "extension_package_untrusted",
        "extension_permission_denied",
        "extension_scope_denied",
        "extension_api_unsupported",
        "extension_instance_stale",
        "extension_resource_limit",
        "extension_quarantined",
        "extension_plan_stale",
        "extension_data_quota_exceeded",
        "extension_recovery_required",
    ] {
        assert!(
            errors["properties"]["code"]["enum"]
                .as_array()
                .expect("error enum")
                .iter()
                .any(|value| value == code),
            "missing error {code}"
        );
    }
    assert_production_keeps_m6_authority_inside_the_approved_boundary();
}

fn decode_hex(value: &str) -> Vec<u8> {
    assert_eq!(value.len() % 2, 0);
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).expect("hex UTF-8");
            u8::from_str_radix(text, 16).expect("hex byte")
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[(byte >> 4) as usize]));
        output.push(char::from(HEX[(byte & 0x0f) as usize]));
    }
    output
}

fn assert_production_keeps_m6_authority_inside_the_approved_boundary() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("Workspace root");
    let daemon = fs::read_to_string(root.join("apps/alcomd/src/lib.rs")).expect("daemon source");
    let protocol = fs::read_to_string(root.join("crates/alcomd-protocol/src/lib.rs"))
        .expect("protocol source");
    assert!(daemon.contains("HelloResult::ready"));
    assert!(daemon.contains("CAPABILITY_EXTENSIONS_LIFECYCLE_V1"));
    assert!(daemon.contains("CAPABILITY_EXTENSIONS_UI_PORTABLE_V1"));
    assert!(protocol.contains("extensions.lifecycle.v1"));
    assert!(protocol.contains("extensions.permissions.v1"));
    assert!(protocol.contains("alcomd:extension/extension-v1@1.0.0"));

    for relative in [
        "apps/alcomd-gui",
        "crates/alcomd-domain",
        "crates/alcomd-platform",
        "crates/alcomd-vpm",
    ] {
        scan_forbidden_m6_publication(&root.join(relative));
    }
}

fn scan_forbidden_m6_publication(path: &Path) {
    if path.is_dir() {
        for entry in fs::read_dir(path).expect("scan source directory") {
            let child = entry.expect("source entry").path();
            let name = child
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            // Browser and integration fixtures record public RPC names; this
            // boundary check applies to production sources, not their tests.
            if !matches!(name, "target" | "node_modules" | "dist" | "tests") {
                scan_forbidden_m6_publication(&child);
            }
        }
        return;
    }
    if !matches!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("rs" | "ts" | "tsx" | "js" | "jsx")
    ) {
        return;
    }
    let content = fs::read_to_string(path).expect("read production source");
    for privileged in [
        "extensions.lifecycle.v1",
        "extensions.permissions.v1",
        "extensions.planInstall",
        "alcomd:extension/extension-v1@1.0.0",
    ] {
        assert!(
            !content.contains(privileged),
            "M6 contract escaped the approved protocol/application/host boundary: {} contains {privileged}",
            path.display()
        );
    }
}

#[test]
fn ordinary_resource_api_is_optional_and_keeps_resource_authority_in_core() {
    let abi: Value = serde_json::from_str(ABI_MATRIX).expect("ABI contract");
    let resources = &abi["optionalHostImports"]["resources"];
    assert_eq!(resources["world"], "alcomd:extension/resources-v1@1.0.0");
    assert_eq!(
        resources["interface"],
        "alcomd:extension/host-resources@1.0.0"
    );
    assert_eq!(resources["invocationKind"], "interactive-ui-action");
    assert!(!WORLD_WIT.contains("host-resources"));
    let world = include_str!("../../../specs/extensions/wit/extension-v1/resources-world.wit");
    assert!(world.contains("include portable-ui-v1;"));
    assert!(world.contains("import host-resources;"));
    let wit = include_str!("../../../specs/extensions/wit/extension-v1/host-resources.wit");
    assert_eq!(wit.matches(": func(").count(), 2);
    assert!(wit.contains("register-repository: func(url: string)"));
    assert!(wit.contains("save-template: func(archive: string)"));
}
