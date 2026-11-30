//! Commit-stage cleanup of fully imported v3 profile files and the confirmed
//! WebView cache directory. The journal permits retry after partial deletion.
//! Other profile content remains in place, including unknown fields and templates.

use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use alcomd_platform::{
    open_plain_file, open_plain_file_for_deletion, project_delete_cleanup,
    resolve_plain_storage_directory, sync_directory,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Plan, assets, cleanup_schema, legacy, read_optional};

#[path = "../litedb.rs"]
mod litedb;

const MAX_JSON: u64 = 8 * 1024 * 1024;
const MAX_DATABASE: u64 = 256 * 1024 * 1024;
const V3_WEBVIEW_CACHE: &str = "com.cqmhv.alcomd3";
const CLEANUP_FILES: &[&str] = &[
    "settings.json",
    "vcc.liteDb",
    "vcc-log.liteDb",
    "config/gui-config.json",
    "config/theme-config.json",
    "config/repositories.json",
    "config/repository-settings.json",
];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AccountCleanup {
    pub(super) number: u32,
    pub(super) plan: Plan,
    pub(super) confirmed: bool,
    source_identity: Vec<u8>,
    config_identity: Option<Vec<u8>>,
    cache_identity: Option<Vec<u8>>,
    files: Vec<ConfirmedFile>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmedFile {
    relative: String,
    identity: Vec<u8>,
    sha256: String,
}

pub(super) fn record_path(workspace: &Path, number: u32) -> PathBuf {
    workspace.join(format!("cleanup-{number}.json"))
}

pub(super) fn prepare(plan: &Plan, number: u32, workspace: &Path) -> Result<AccountCleanup> {
    let path = record_path(workspace, number);
    if let Some(record) = read_optional::<AccountCleanup>(&path)? {
        ensure!(
            record.confirmed && record.number == number && record.plan == *plan,
            "recorded account cleanup belongs to another migration"
        );
        return Ok(record);
    }
    let (source, source_identity) = resolve_plain_storage_directory(&plan.source)?;
    ensure!(
        source == plan.source && legacy::snapshot(&source)? == plan.source_sha256,
        "v3 source changed before account cleanup approval"
    );
    let config = source.join("config");
    let config_identity = match config.symlink_metadata() {
        Ok(_) => Some(resolve_plain_storage_directory(&config)?.1),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let files = confirmed_files(&source)?;
    let cache_identity = capture_cache_identity(
        source
            .parent()
            .context("v3 source has no account data parent")?,
    )?;
    ensure!(
        resolve_plain_storage_directory(&source)?.1 == source_identity
            && legacy::snapshot(&source)? == plan.source_sha256,
        "v3 source changed while preparing account cleanup"
    );
    let record = AccountCleanup {
        number,
        plan: plan.clone(),
        confirmed: true,
        source_identity,
        config_identity,
        cache_identity,
        files,
    };
    assets::publish_bytes(&path, &serde_json::to_vec(&record)?)?;
    Ok(record)
}

fn confirmed_files(root: &Path) -> Result<Vec<ConfirmedFile>> {
    let mut files = Vec::new();
    for relative in CLEANUP_FILES {
        let path = root.join(relative);
        let (mut file, identity) = match open_plain_file(&path) {
            Ok(value) => value,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let before = file.metadata()?;
        let limit = if *relative == "vcc.liteDb" {
            MAX_DATABASE
        } else {
            MAX_JSON
        };
        ensure!(before.len() <= limit, "v3 cleanup file exceeds its limit");
        let mut bytes = Vec::new();
        (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == before.len()
                && file.metadata()?.modified()? == before.modified()?,
            "v3 cleanup file changed during audit"
        );
        let understood = match *relative {
            "vcc-log.liteDb" => bytes.is_empty(),
            "vcc.liteDb" => litedb::fully_understood_for_cleanup(&bytes)?,
            _ => cleanup_schema::fully_understood_json(relative, &bytes)?,
        };
        if understood {
            files.push(ConfirmedFile {
                relative: (*relative).to_owned(),
                identity,
                sha256: assets::format_digest(&Sha256::digest(&bytes).into()),
            });
        }
    }
    Ok(files)
}

pub(super) fn apply(record: &AccountCleanup) -> Result<()> {
    ensure!(record.confirmed, "v3 cleanup instance was not confirmed");
    apply_files(
        &record.plan.source,
        &record.source_identity,
        record.config_identity.as_deref(),
        &record.files,
    )?;
    apply_cache(
        record
            .plan
            .source
            .parent()
            .context("v3 source has no account data parent")?,
        record.cache_identity.as_deref(),
    )
}

pub(super) fn capture_cache_identity(local: &Path) -> Result<Option<Vec<u8>>> {
    let (local, _) = resolve_plain_storage_directory(local)?;
    let cache = local.join(V3_WEBVIEW_CACHE);
    match cache.symlink_metadata() {
        Ok(_) => Ok(Some(resolve_plain_storage_directory(&cache)?.1)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn apply_cache(local: &Path, expected: Option<&[u8]>) -> Result<()> {
    let (local, _) = resolve_plain_storage_directory(local)?;
    let cache = local.join(V3_WEBVIEW_CACHE);
    let Some(expected) = expected else {
        return Ok(());
    };
    match resolve_plain_storage_directory(&cache) {
        Ok((_, identity)) => ensure!(
            identity == expected,
            "confirmed v3 WebView cache directory was replaced"
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    project_delete_cleanup(&cache).context("could not clean confirmed v3 WebView cache")?;
    ensure!(
        !cache.try_exists()?,
        "confirmed v3 WebView cache has remaining content"
    );
    sync_directory(&local)?;
    Ok(())
}

fn apply_files(
    source: &Path,
    source_identity: &[u8],
    config_identity: Option<&[u8]>,
    files: &[ConfirmedFile],
) -> Result<()> {
    let (source, identity) = match resolve_plain_storage_directory(source) {
        Ok(value) => value,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        identity == source_identity,
        "v3 source directory was replaced before cleanup"
    );
    if let Some(expected) = config_identity {
        match resolve_plain_storage_directory(&source.join("config")) {
            Ok((_, current)) => ensure!(current == expected, "v3 config directory was replaced"),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let mut seen = BTreeSet::new();
    for item in files {
        ensure!(
            CLEANUP_FILES.contains(&item.relative.as_str()) && seen.insert(&item.relative),
            "account cleanup record contains an unapproved file"
        );
        ensure!(
            resolve_plain_storage_directory(&source)?.1 == source_identity,
            "v3 source directory changed during cleanup"
        );
        if item.relative.starts_with("config/") {
            match resolve_plain_storage_directory(&source.join("config")) {
                Ok((_, current)) => ensure!(
                    current
                        == config_identity
                            .context("v3 config directory has no recorded identity")?,
                    "v3 config directory changed during cleanup"
                ),
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            }
        }
        let path = source.join(&item.relative);
        let held = match open_plain_file_for_deletion(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        ensure!(
            held.identity() == item.identity && assets::hash(held.file())? == item.sha256,
            "confirmed v3 cleanup file changed"
        );
        held.delete()?;
        sync_directory(path.parent().context("cleanup file has no parent")?)?;
    }
    let config = source.join("config");
    if let Some(expected) = config_identity {
        match resolve_plain_storage_directory(&config) {
            Ok((_, current)) => {
                ensure!(current == expected, "v3 config directory was replaced");
                remove_if_empty(&config)?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    ensure!(
        resolve_plain_storage_directory(&source)?.1 == source_identity,
        "v3 source directory changed during cleanup"
    );
    remove_if_empty(&source)?;
    Ok(())
}

fn remove_if_empty(path: &Path) -> Result<()> {
    match fs::remove_dir(path) {
        Ok(()) => sync_directory(path.parent().context("cleanup directory has no parent")?)?,
        Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_retains_unknown_and_retries_exact_files() -> Result<()> {
        let root = std::env::temp_dir().join(format!("alcomd-v3-cleanup-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("config"))?;
        fs::write(root.join("settings.json"), br#"{"userProjects":[]}"#)?;
        fs::write(
            root.join("config/gui-config.json"),
            br#"{"futurePreference":1}"#,
        )?;
        fs::write(root.join("user-content.txt"), b"keep")?;
        let source_identity = resolve_plain_storage_directory(&root)?.1;
        let config_identity = resolve_plain_storage_directory(&root.join("config"))?.1;
        let files = confirmed_files(&root)?;
        assert_eq!(files.len(), 1);
        apply_files(&root, &source_identity, Some(&config_identity), &files)?;
        assert!(!root.join("settings.json").exists());
        assert!(root.join("config/gui-config.json").exists());
        assert_eq!(fs::read(root.join("user-content.txt"))?, b"keep");
        apply_files(&root, &source_identity, Some(&config_identity), &files)?;
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn changed_file_stops_cleanup_and_retry_finishes_only_confirmed_files() -> Result<()> {
        let root = std::env::temp_dir().join(format!("alcomd-v3-cleanup-{}", uuid::Uuid::new_v4()));
        let config = root.join("config");
        fs::create_dir_all(&config)?;
        fs::write(root.join("settings.json"), br#"{"userProjects":[]}"#)?;
        let original = br#"{"fullscreen":false}"#;
        fs::write(config.join("gui-config.json"), original)?;
        let source_identity = resolve_plain_storage_directory(&root)?.1;
        let config_identity = resolve_plain_storage_directory(&config)?.1;
        let files = confirmed_files(&root)?;
        assert_eq!(files.len(), 2);

        fs::write(config.join("gui-config.json"), br#"{"fullscreen":true}"#)?;
        assert!(apply_files(&root, &source_identity, Some(&config_identity), &files).is_err());
        assert!(!root.join("settings.json").exists());
        assert!(config.join("gui-config.json").exists());

        fs::write(config.join("gui-config.json"), original)?;
        apply_files(&root, &source_identity, Some(&config_identity), &files)?;
        assert!(!root.exists());
        Ok(())
    }

    #[test]
    fn replaced_config_directory_is_retained() -> Result<()> {
        let root = std::env::temp_dir().join(format!("alcomd-v3-cleanup-{}", uuid::Uuid::new_v4()));
        let config = root.join("config");
        fs::create_dir_all(&config)?;
        fs::write(config.join("gui-config.json"), br#"{"fullscreen":false}"#)?;
        let source_identity = resolve_plain_storage_directory(&root)?.1;
        let config_identity = resolve_plain_storage_directory(&config)?.1;
        let files = confirmed_files(&root)?;
        let moved = root.join("original-config");
        fs::rename(&config, &moved)?;
        fs::create_dir(&config)?;
        fs::write(config.join("gui-config.json"), br#"{"fullscreen":false}"#)?;
        assert!(apply_files(&root, &source_identity, Some(&config_identity), &files).is_err());
        assert!(config.join("gui-config.json").exists());
        assert!(moved.join("gui-config.json").exists());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn webview_cache_removes_arbitrary_content_and_rejects_replaced_root() -> Result<()> {
        let local = std::env::temp_dir().join(format!(
            "alcomd-v3-webview-cleanup-{}",
            uuid::Uuid::new_v4()
        ));
        let cache = local.join(V3_WEBVIEW_CACHE);
        fs::create_dir_all(cache.join("nested"))?;
        fs::write(cache.join("nested/unknown.bin"), b"cache")?;
        let expected = capture_cache_identity(&local)?.context("missing cache identity")?;
        let displaced = local.join("displaced-cache");
        fs::rename(&cache, &displaced)?;
        fs::create_dir(&cache)?;
        fs::write(cache.join("other.txt"), b"keep")?;
        assert!(apply_cache(&local, Some(&expected)).is_err());
        assert_eq!(fs::read(cache.join("other.txt"))?, b"keep");
        fs::remove_dir_all(&cache)?;
        fs::rename(&displaced, &cache)?;
        let external = local.join("external");
        fs::create_dir(&external)?;
        fs::write(external.join("sentinel.txt"), b"preserve")?;
        std::os::windows::fs::symlink_dir(&external, cache.join("nested/linked"))?;
        apply_cache(&local, Some(&expected))?;
        assert!(!cache.exists());
        assert_eq!(fs::read(external.join("sentinel.txt"))?, b"preserve");
        apply_cache(&local, Some(&expected))?;
        fs::remove_dir_all(&local)?;
        Ok(())
    }
}
