use super::*;
use rusqlite::types::Value;

const EXTENSION: &str = "dev.alcomd.authority-test";
const PLAN: &str = "11111111-2222-4333-8444-555555555555";

fn extension_fixture() -> Connection {
    let db = current_schema_fixture();
    crate::m6::seed_resource_provider(&db, EXTENSION, "enabled");
    db.execute("INSERT INTO extension_instances(extension_id,instance_id,lifecycle_generation,package_digest,daemon_epoch,runtime_state,started_at_ms,updated_at_ms)
        VALUES (?1,?2,1,zeroblob(32),?3,'running',10,20)",
        params![EXTENSION,Uuid::new_v4().to_string(),Uuid::new_v4().to_string()]).expect("instance");
    for _ in 0..3 {
        db.execute("INSERT INTO events(event_id,kind,aggregate_kind,aggregate_id,aggregate_revision,principal_id,occurred_at_ms,payload_json) VALUES (?1,'state.check.succeeded','operation',?2,1,'builtin:local-owner',20,'{}')",params![Uuid::new_v4().to_string(),Uuid::new_v4().to_string()]).expect("event");
    }
    db.execute(
        "DELETE FROM events WHERE sequence=(SELECT max(sequence) FROM events)",
        [],
    )
    .expect("keep sequence above live max");
    db
}

fn extension_plan_fixture() -> Connection {
    let db = extension_fixture();
    db.execute("INSERT INTO extension_plans(plan_id,owner_principal_id,action,state,extension_id,version,package_digest,archive_digest,
            evidence_json,data_directory_id,enable,onboarding,plan_fingerprint,created_at_ms)
        VALUES (?1,'builtin:local-owner','install','unapplied','dev.example.frozen-plan','1.0.0',zeroblob(32),zeroblob(32),
            json_object('extensionId','dev.example.frozen-plan','version','1.0.0'),?2,0,0,zeroblob(32),20)",
        params![PLAN,Uuid::new_v4().to_string()]).expect("nonempty frozen plan");
    db
}

fn rows(db: &Connection) -> Vec<(String, Vec<Vec<Value>>)> {
    let mut names = db
        .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
        .expect("valid isolated authority fixture");
    let names = names
        .query_map([], |r| r.get::<_, String>(0))
        .expect("valid isolated authority fixture")
        .collect::<Result<Vec<_>, _>>()
        .expect("valid isolated authority fixture");
    names
        .into_iter()
        .map(|name| {
            let mut query = db
                .prepare(&format!(
                    "SELECT * FROM \"{}\" ORDER BY rowid",
                    name.replace('"', "\"\"")
                ))
                .expect("valid isolated authority fixture");
            let count = query.column_count();
            let values = query
                .query_map([], |r| {
                    (0..count)
                        .map(|i| r.get(i))
                        .collect::<Result<Vec<Value>, _>>()
                })
                .expect("valid isolated authority fixture")
                .collect::<Result<Vec<_>, _>>()
                .expect("valid isolated authority fixture");
            (name, values)
        })
        .collect()
}

#[test]
fn a_live_version_must_match_its_provider_identity_digest_and_data_directory() {
    let db = extension_fixture();
    crate::m6::seed_resource_provider(&db, "dev.alcomd.other", "enabled");
    for mutation in [
        "UPDATE extensions SET version_id=(SELECT version_id FROM extensions WHERE extension_id='dev.alcomd.other')",
        "UPDATE extensions SET package_digest=randomblob(32)",
        "UPDATE extensions SET data_directory_id=(SELECT data_directory_id FROM extensions WHERE extension_id='dev.alcomd.other')",
        "UPDATE extension_versions SET archive_digest=randomblob(32)",
        "DELETE FROM extension_versions",
        "INSERT INTO extension_data_directories (extension_id,directory_id,current,created_at_ms) SELECT extension_id,version_id,1,23 FROM extensions",
        "INSERT INTO extension_instances SELECT * FROM extension_instances",
    ] {
        assert!(db.execute(mutation, []).is_err(), "{mutation}");
    }
    db.execute("DELETE FROM extensions WHERE extension_id=?1", [EXTENSION])
        .expect("uninstall");
    for (table, expected) in [
        ("extension_instances", 0),
        ("extension_versions", 1),
        ("extension_data_directories", 1),
    ] {
        let actual: u32 = db
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE extension_id=?1"),
                [EXTENSION],
                |r| r.get(0),
            )
            .expect("count");
        assert_eq!(actual, expected, "{table}");
    }
}

#[test]
fn extension_plan_freezes_identity_package_activation_and_data_selection() {
    let db = extension_plan_fixture();
    let before = rows(&db);
    for mutation in [
        "extension_id='dev.example.other'",
        "evidence_json=json_set(evidence_json,'$.sourceLocator','replaced-source')",
        "evidence_json=json_set(evidence_json,'$.installationTerms',json_object('text','replacement'))",
        "evidence_json=json_set(evidence_json,'$.presentation',json_object('displayName','replacement'))",
        "package_digest=randomblob(32)",
        "archive_digest=randomblob(32)",
        "enable=1",
        "onboarding=1",
        "data_choice='reuse'",
        "data_directory_id=plan_id",
        "owner_principal_id='other-owner'",
        "plan_fingerprint=randomblob(32)",
        "state='applied'",
    ] {
        assert!(
            db.execute(&format!("UPDATE extension_plans SET {mutation}"), [])
                .is_err(),
            "{mutation}"
        );
        assert_eq!(rows(&db), before);
    }
    let op = "22222222-2222-4222-8222-222222222222";
    db.execute("INSERT INTO operations(operation_id,kind,state,revision,owner_principal_id,request_json,created_at_ms,updated_at_ms)
       VALUES (?1,'extensions.install','queued',1,'builtin:local-owner','{}',21,21)",[op]).expect("operation");
    let commit_plan = "UPDATE extension_plans SET state='applied',apply_operation_id=?1";
    assert!(
        db.execute(&format!("{commit_plan},enable=1"), [op])
            .is_err()
    );
    assert_eq!(db.execute(commit_plan, [op]).expect("apply"), 1);
    assert!(db.execute(commit_plan, [op]).is_err());
}
