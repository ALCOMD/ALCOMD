#[path = "support/state.rs"]
mod state;

use alcomd_application::package_archive_limits::{
    MAX_ARCHIVE_BYTES, MAX_ENTRY_BYTES, MAX_EXPANSION_RATIO, MAX_TOTAL_UNCOMPRESSED_BYTES,
};
use serde_json::{Value, json};

#[test]
fn native_manifest_and_layout_are_closed() {
    let manifest: Value = serde_json::from_str(include_str!(
        "../../../specs/extensions/manifest-v1.schema.json"
    ))
    .expect("valid fixture");
    let profile: Value = serde_json::from_str(include_str!(
        "../../../specs/extensions/package-profile-v1.json"
    ))
    .expect("valid fixture");
    assert_eq!(manifest["additionalProperties"], false);
    for field in [
        "id",
        "displayName",
        "version",
        "api",
        "schema",
        "author",
        "backend",
        "resources",
        "cli",
        "mcp",
        "ui",
    ] {
        assert!(manifest["properties"][field].is_object(), "{field}");
    }
    assert_eq!(manifest["properties"]["api"]["const"], 1);
    assert_eq!(manifest["properties"]["schema"]["const"], 1);
    assert_eq!(profile["requiredRootEntries"], json!(["package.json"]));
    assert_eq!(
        profile["allowedRoots"],
        json!([
            "package.json",
            "LICENSE.md",
            "bin/",
            "resources/",
            "ui/",
            "cli/",
            "mcp/"
        ])
    );
    assert_eq!(profile["zip64"], false);
    assert_eq!(profile["compressionMethods"], json!(["stored", "deflate"]));
    let limits = &profile["limits"];
    for (key, v) in [
        ("archiveBytes", MAX_ARCHIVE_BYTES),
        ("singleRegularFileBytes", MAX_ENTRY_BYTES),
        ("totalUncompressedBytes", MAX_TOTAL_UNCOMPRESSED_BYTES),
        ("expansionRatio", MAX_EXPANSION_RATIO),
        ("entries", 1024),
        ("pathDepth", 16),
        ("normalizedPathUtf8Bytes", 512),
    ] {
        assert_eq!(limits[key], v);
    }
    let vectors: Value =
        serde_json::from_str(include_str!("../fixtures/m6/hostile-package-vectors.json"))
            .expect("valid fixture");
    assert_eq!(vectors["profile"], profile["format"]);
    for name in [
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
        assert!(
            vectors["rejected"]
                .as_array()
                .expect("array")
                .iter()
                .any(|item| item["name"] == name)
        );
    }
}

#[test]
fn fresh_state_separates_programs_data_decisions_and_receipts() {
    let db = state::current();
    for (table, fields) in [
        (
            "extensions",
            &[
                "version_id",
                "package_digest",
                "lifecycle_generation",
                "quarantine_state",
                "revision",
            ][..],
        ),
        (
            "extension_versions",
            &["evidence_json", "archive_digest", "package_digest"],
        ),
        (
            "extension_instances",
            &["instance_id", "daemon_epoch", "lifecycle_generation"],
        ),
        ("extension_data_directories", &["extension_id"]),
        (
            "extension_plans",
            &["plan_fingerprint", "apply_operation_id"],
        ),
        (
            "extension_entry_calls",
            &[
                "execution_id",
                "principal_id",
                "request_fingerprint",
                "package_digest",
                "instance_id",
                "result_json",
            ],
        ),
        (
            "extension_entry_steps",
            &[
                "call_id",
                "step_id",
                "principal_id",
                "receipt_json",
                "operation_id",
            ],
        ),
        ("extension_crashes", &["extension_id"]),
        ("extension_filesystem_journal", &["operation_id"]),
    ] {
        let sql = state::definition(&db, "table", table);
        for field in fields {
            assert!(sql.contains(field), "{table}.{field}")
        }
    }
    for name in ["extension_step_accepted", "extension_step_completed"] {
        let trigger = state::definition(&db, "trigger", name);
        for field in [
            "idempotency_records",
            "extension_entry_steps",
            "principal_id",
            "idempotency_key",
            "method",
        ] {
            assert!(trigger.contains(field), "{field}")
        }
    }
    assert_eq!(
        db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .expect("valid fixture"),
        0
    );
}

#[test]
fn native_process_budget_and_hello_match_the_handshake() {
    let profile: Value = serde_json::from_str(include_str!(
        "../../../specs/extensions/runtime-limits-v1.json"
    ))
    .expect("valid fixture");
    assert_eq!(profile["protocol"], 1);
    for (key, v) in [
        ("frameBytes", 1_048_576),
        ("concurrent", 8),
        ("queued", 64),
        ("handshakeMs", 5000),
        ("replyMs", 30000),
        ("shutdownMs", 5000),
        ("idleMs", 30000),
        ("crashWindowMs", 300000),
    ] {
        assert_eq!(profile[key], v)
    }
    assert_eq!(profile["retryDelaysMs"], json!([1000, 5000]));
    let frames: Value = serde_json::from_str(include_str!(
        "../../../specs/extensions/native-protocol-v1.schema.json"
    ))
    .expect("valid fixture");
    for kind in [
        "request",
        "response",
        "error",
        "hello",
        "coreRequest",
        "activity",
        "invoke",
        "setMode",
        "taskStart",
        "taskProgress",
        "taskComplete",
        "taskAccepted",
        "taskStatus",
    ] {
        assert_eq!(frames["$defs"][kind]["additionalProperties"], false)
    }
    let hello = &frames["$defs"]["hello"];
    assert_eq!(hello["properties"]["protocol"]["const"], 1);
    for key in [
        "instanceId",
        "packageDigest",
        "extensionId",
        "dataDirectory",
        "runMode",
    ] {
        assert!(
            hello["required"]
                .as_array()
                .expect("array")
                .contains(&json!(key))
        )
    }
}
