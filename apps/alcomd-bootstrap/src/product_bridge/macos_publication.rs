//! The only elevated operation is publishing this product in /Applications.
//! Account initialization and Core registration remain in the ordinary bridge.
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};

use super::Bundle;

const APPLICATIONS: &str = "/Applications";
#[cfg(target_os = "macos")]
const STAGED_APPLICATION: &str = "application.app";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Publication {
    schema: u32,
    transaction_id: uuid::Uuid,
    stage_nonce: uuid::Uuid,
    owner_uid: u32,
    parent_identity: Vec<u8>,
    stage_root_identity: Vec<u8>,
    stage_identity: Vec<u8>,
    product_manifest_sha256: String,
}

pub(super) fn stage_root(transaction: uuid::Uuid, nonce: uuid::Uuid) -> PathBuf {
    stage_root_at(Path::new(APPLICATIONS), transaction, nonce)
}

pub(super) fn stage_root_at(parent: &Path, transaction: uuid::Uuid, nonce: uuid::Uuid) -> PathBuf {
    parent.join(format!(".alcomd-product-{transaction}-{nonce}"))
}

fn destination(bundle: &Bundle) -> anyhow::Result<PathBuf> {
    let name = Path::new(bundle.application_bundle);
    ensure!(
        name.components().count() == 1
            && matches!(name.components().next(), Some(Component::Normal(_)))
            && name.extension().is_some_and(|extension| extension == "app")
            && !bundle.application_bundle.chars().any(char::is_control),
        "embedded product does not name one application bundle"
    );
    Ok(Path::new(APPLICATIONS).join(name))
}

pub(super) fn validate_destination(bundle: &Bundle, requested: &Path) -> anyhow::Result<()> {
    ensure!(
        requested == destination(bundle)?,
        "application deployment must use the product's system application destination"
    );
    Ok(())
}

fn validate_publication(value: &Publication, bundle: &Bundle) -> anyhow::Result<()> {
    destination(bundle)?;
    ensure!(
        value.schema == 1
            && !value.transaction_id.is_nil()
            && !value.stage_nonce.is_nil()
            && value.owner_uid > 0
            && value.product_manifest_sha256 == bundle.product_manifest_sha256
            && [
                &value.parent_identity,
                &value.stage_root_identity,
                &value.stage_identity,
            ]
            .iter()
            .all(|identity| !identity.is_empty() && identity.len() <= 128),
        "application publication does not bind this signed product and filesystem objects"
    );
    Ok(())
}

fn protected_system_parent(uid: u32, gid: u32, mode: u32) -> bool {
    // Darwin's wheel (0) and admin (80) are privileged system groups. A
    // root-owned directory writable by an ordinary group is not protected.
    uid == 0 && mode & 0o002 == 0 && (mode & 0o020 == 0 || matches!(gid, 0 | 80))
}

#[derive(Debug, Eq, PartialEq)]
enum PublicationState {
    Pending,
    Published { remove_empty_root: bool },
}

fn publication_state(
    expected_root: &[u8],
    expected_stage: &[u8],
    root: Option<&[u8]>,
    stage: Option<&[u8]>,
    target: Option<&[u8]>,
) -> anyhow::Result<PublicationState> {
    ensure!(
        root.is_none_or(|identity| identity == expected_root),
        "application publication root was replaced"
    );
    if let Some(target) = target {
        ensure!(
            target == expected_stage && stage.is_none(),
            "application destination or published stage was taken over"
        );
        Ok(PublicationState::Published {
            remove_empty_root: root.is_some(),
        })
    } else {
        ensure!(
            root.is_some() && stage == Some(expected_stage),
            "application stage objects changed before authorized publication"
        );
        Ok(PublicationState::Pending)
    }
}

fn shell_quote(text: &str) -> anyhow::Result<String> {
    ensure!(
        text.len() <= 64 * 1024 && !text.chars().any(char::is_control),
        "authorization argument is not bounded single-line text"
    );
    Ok(format!("'{}'", text.replace('\'', "'\\''")))
}

fn authorization_script(command: &str) -> anyhow::Result<String> {
    let command = format!(
        "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/sh -c {}",
        shell_quote(command)?
    );
    Ok(format!(
        "do shell script \"{}\" with administrator privileges",
        command.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

fn stage_command(stage: &Path, uid: u32) -> anyhow::Result<String> {
    ensure!(uid > 0, "application staging requires an ordinary account");
    ensure!(
        stage.parent() == Some(Path::new(APPLICATIONS))
            && stage
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(valid_stage_name),
        "application staging escaped its transaction directory"
    );
    let stage = shell_quote(stage.to_str().context("non-Unicode stage directory")?)?;
    // No -p and no adoption: an existing directory is never chowned.
    Ok(format!(
        "set -eu; umask 077; /bin/mkdir -m 0700 {stage}; /usr/sbin/chown {uid} {stage}"
    ))
}

fn valid_stage_name(name: &str) -> bool {
    let Some(value) = name.strip_prefix(".alcomd-product-") else {
        return false;
    };
    value.is_ascii()
        && value.len() == 73
        && value.as_bytes()[36] == b'-'
        && uuid::Uuid::parse_str(&value[..36]).is_ok_and(|value| !value.is_nil())
        && uuid::Uuid::parse_str(&value[37..]).is_ok_and(|value| !value.is_nil())
}

fn publication_command(
    executable: &Path,
    executable_sha256: &str,
    publication: &str,
    transaction: uuid::Uuid,
) -> anyhow::Result<String> {
    ensure!(
        executable
            .to_str()
            .is_some_and(|path| path.starts_with('/') && !path.starts_with("//"))
            && executable_sha256.len() == 64
            && executable_sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "invalid verified publication worker"
    );
    let executable = shell_quote(executable.to_str().context("non-Unicode bridge path")?)?;
    let publication = shell_quote(publication)?;
    // The source may change during cp. Only the completed, root-private copy's
    // fixed digest authorizes execution; no user-writable image is ever exec'd.
    Ok(format!(
        "set -eu; umask 077; work=$(/usr/bin/mktemp -d /private/var/root/.alcomd-product-worker-{transaction}.XXXXXXXX); \
         trap '/bin/rm -f \"$work/worker\"; /bin/rmdir \"$work\"' 0; \
         /bin/cp {executable} \"$work/worker\"; /bin/chmod 0700 \"$work/worker\"; \
         actual=$(/usr/bin/shasum -a 256 \"$work/worker\"); \
         test \"${{actual%% *}}\" = {executable_sha256}; \
         \"$work/worker\" --macos-publish {publication}"
    ))
}

#[cfg(target_os = "macos")]
fn current_uid() -> anyhow::Result<u32> {
    let output = std::process::Command::new("/usr/bin/id")
        .arg("-u")
        .env_clear()
        .output()?;
    ensure!(
        output.status.success() && output.stdout.len() <= 32,
        "cannot identify the application deployment account"
    );
    Ok(std::str::from_utf8(&output.stdout)?.trim().parse()?)
}

#[cfg(target_os = "macos")]
pub(super) fn require_ordinary_account() -> anyhow::Result<()> {
    ensure!(
        current_uid()? > 0,
        "application deployment must initialize state under the original ordinary account"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn authorize(command: &str) -> anyhow::Result<()> {
    let status = std::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(authorization_script(command)?)
        .env_clear()
        .status()?;
    ensure!(
        status.success(),
        "application publication was not authorized or did not finish"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn system_application_parent(expected_identity: &[u8]) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let parent = Path::new(APPLICATIONS);
    let metadata = std::fs::symlink_metadata(parent)?;
    ensure!(
        metadata.is_dir()
            && !metadata.is_symlink()
            && protected_system_parent(metadata.uid(), metadata.gid(), metadata.mode())
            && super::file_identity_key(parent)? == expected_identity,
        "system application directory changed or is not protected"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn create_stage(stage: &Path, parent_identity: &[u8]) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let uid = current_uid()?;
    system_application_parent(parent_identity)?;
    authorize(&stage_command(stage, uid)?)?;
    system_application_parent(parent_identity)?;
    let metadata = std::fs::symlink_metadata(stage)?;
    ensure!(
        metadata.is_dir()
            && !metadata.is_symlink()
            && metadata.uid() == uid
            && metadata.mode() & 0o777 == 0o700,
        "authorized application stage is not owned by the original account"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn publish(bundle: &Bundle, preparation: &super::MacPreparation) -> anyhow::Result<()> {
    validate_destination(bundle, &preparation.destination)?;
    ensure!(
        preparation.stage_root == stage_root(preparation.transaction_id, preparation.stage_nonce)
            && preparation.stage == preparation.stage_root.join(STAGED_APPLICATION),
        "application preparation does not name the fixed transaction stage"
    );
    let value = Publication {
        schema: 1,
        transaction_id: preparation.transaction_id,
        stage_nonce: preparation.stage_nonce,
        owner_uid: current_uid()?,
        parent_identity: preparation.parent_identity.clone(),
        stage_root_identity: preparation.stage_root_identity.clone(),
        stage_identity: preparation.stage_identity.clone(),
        product_manifest_sha256: preparation.product_manifest_sha256.clone(),
    };
    validate_publication(&value, bundle)?;
    system_application_parent(&value.parent_identity)?;
    let executable = std::env::current_exe()?;
    let (file, _) = alcomd_platform::open_plain_file(&executable)?;
    let sha256 = super::hash_file(&file)?;
    authorize(&publication_command(
        &executable,
        &sha256,
        &serde_json::to_string(&value)?,
        value.transaction_id,
    )?)
}

#[cfg(target_os = "macos")]
pub(super) fn needs_authorized_recovery(
    preparation: &super::MacPreparation,
) -> anyhow::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    if preparation.stage_root.parent() != Some(Path::new(APPLICATIONS)) {
        return Ok(false);
    }
    let metadata = std::fs::symlink_metadata(&preparation.stage_root)?;
    Ok(metadata.uid() == 0)
}

#[cfg(target_os = "macos")]
fn verify_root_worker() -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt;
    ensure!(
        current_uid()? == 0,
        "application publication worker requires system authorization"
    );
    let executable = std::env::current_exe()?;
    let cache = executable.parent().context("worker has no private cache")?;
    ensure!(
        cache.parent() == Some(Path::new("/private/var/root"))
            && cache
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".alcomd-product-worker-"))
            && executable.file_name().is_some_and(|name| name == "worker"),
        "publication worker did not start from its protected system copy"
    );
    for ancestor in executable.ancestors() {
        let metadata = std::fs::symlink_metadata(ancestor)?;
        ensure!(
            !metadata.is_symlink()
                && metadata.uid() == 0
                && metadata.mode() & 0o022 == 0
                && (ancestor == executable && metadata.is_file()
                    || ancestor != executable && metadata.is_dir()),
            "publication worker cache is not protected from ordinary users"
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn verify_unprivileged_tree(
    path: &Path,
    uid: u32,
    depth: usize,
    entries: &mut usize,
) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt;
    ensure!(
        depth < 24 && *entries < 8192,
        "application ownership inventory exceeds its limit"
    );
    *entries += 1;
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(
        !metadata.is_symlink() && metadata.uid() == uid && metadata.mode() & 0o6022 == 0,
        "application tree contains privileged or mutable foreign objects"
    );
    if metadata.is_dir() {
        super::resolve_plain_storage_directory(path)?;
        for entry in std::fs::read_dir(path)? {
            verify_unprivileged_tree(&entry?.path(), uid, depth + 1, entries)?;
        }
    } else {
        alcomd_platform::open_plain_file(path)?;
        ensure!(
            metadata.is_file(),
            "application tree contains a special file"
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn optional_identity(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    match super::file_identity_key(path) {
        Ok(identity) => Ok(Some(identity)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(target_os = "macos")]
fn remove_empty_publication_root(root: &Path, value: &Publication) -> anyhow::Result<()> {
    system_application_parent(&value.parent_identity)?;
    ensure!(
        super::file_identity_key(root)? == value.stage_root_identity
            && std::fs::read_dir(root)?.next().is_none(),
        "published application stage root changed or contains unknown entries"
    );
    super::sync_directory(root)?;
    // No recursive deletion: unknown entries always make cleanup fail closed.
    std::fs::remove_dir(root)?;
    super::sync_directory(Path::new(APPLICATIONS))?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn worker(input: &str) -> anyhow::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    ensure!(
        input.len() <= super::RECORD_LIMIT as usize,
        "publication request exceeds its limit"
    );
    verify_root_worker()?;
    let value: Publication = serde_json::from_str(input)?;
    let bundle = super::embedded().context("publication worker has no signed product input")?;
    validate_publication(&value, &bundle)?;
    system_application_parent(&value.parent_identity)?;
    let root = stage_root(value.transaction_id, value.stage_nonce);
    let stage = root.join(STAGED_APPLICATION);
    let target = destination(&bundle)?;
    let root_identity = optional_identity(&root)?;
    let stage_identity = if root_identity.is_some() {
        optional_identity(&stage)?
    } else {
        None
    };
    let target_identity = optional_identity(&target)?;
    let state = publication_state(
        &value.stage_root_identity,
        &value.stage_identity,
        root_identity.as_deref(),
        stage_identity.as_deref(),
        target_identity.as_deref(),
    )?;
    if let PublicationState::Published { remove_empty_root } = state {
        super::verify_macos_application(&target, bundle.product_manifest_sha256)?;
        ensure!(
            super::file_identity_key(&target)? == value.stage_identity,
            "published application changed during recovery"
        );
        if remove_empty_root {
            remove_empty_publication_root(&root, &value)?;
        }
        return Ok(());
    }
    let metadata = std::fs::symlink_metadata(&root)?;
    ensure!(
        metadata.is_dir()
            && !metadata.is_symlink()
            && (metadata.uid() == 0 || metadata.uid() == value.owner_uid),
        "application stage must belong to the original ordinary account or its publication worker"
    );
    // /Applications protects this leaf from the ordinary owner replacing it.
    // Taking only this directory removes the owner's ability to replace child
    // entries, including through directory handles opened before authorization.
    // A crash here is recovered by the same object identities in the user's intent.
    std::os::unix::fs::chown(&root, Some(0), Some(0))?;
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))?;
    ensure!(
        super::file_identity_key(&root)? == value.stage_root_identity,
        "authorized stage root changed"
    );
    verify_unprivileged_tree(&stage, value.owner_uid, 0, &mut 0)?;
    super::verify_macos_application(&stage, bundle.product_manifest_sha256)?;
    system_application_parent(&value.parent_identity)?;
    ensure!(
        super::file_identity_key(&root)? == value.stage_root_identity
            && super::file_identity_key(&stage)? == value.stage_identity,
        "application stage objects changed during product verification"
    );
    // Atomic exclusive rename is the only product write. No subprocess from the
    // staged product is executed, and no account state or Core registration is touched.
    super::publish_path_no_replace(&stage, &target)?;
    super::sync_directory(&root)?;
    super::sync_directory(Path::new(APPLICATIONS))?;
    ensure!(
        super::file_identity_key(&target)? == value.stage_identity,
        "authorized application publication changed identity"
    );
    remove_empty_publication_root(&root, &value)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle() -> Bundle {
        Bundle {
            format: "dmg",
            product_manifest_sha256: "signed-product",
            installer: "product.dmg",
            initializer: "runtime/initializer",
            application_bundle: "ALCOMD.app",
            files: &[],
        }
    }

    #[test]
    fn elevated_publication_has_no_arbitrary_destination_or_stage_path() -> anyhow::Result<()> {
        let product = bundle();
        validate_destination(&product, Path::new("/Applications/ALCOMD.app"))?;
        for invalid in [
            "/tmp/ALCOMD.app",
            "/Applications/Other.app",
            "/Applications/../ALCOMD.app",
        ] {
            assert!(validate_destination(&product, Path::new(invalid)).is_err());
        }
        let mut malformed = bundle();
        malformed.application_bundle = "../Other.app";
        assert!(destination(&malformed).is_err());
        let root = stage_root(uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        stage_command(&root, 501)?;
        assert!(
            stage_command(
                Path::new("/Applications/.alcomd-product-x;touch /tmp/pwn"),
                501
            )
            .is_err()
        );
        assert!(stage_command(&root, 0).is_err());
        assert!(
            stage_command(
                &Path::new("/tmp").join(root.file_name().context("stage name")?),
                501
            )
            .is_err()
        );
        let custom_parent = Path::new("/Users/example/Applications");
        let ordinary_stage =
            stage_root_at(custom_parent, uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        assert_eq!(ordinary_stage.parent(), Some(custom_parent));
        assert!(stage_command(&ordinary_stage, 501).is_err());
        Ok(())
    }

    #[test]
    fn authorization_quotes_paths_and_executes_only_the_digest_checked_root_copy()
    -> anyhow::Result<()> {
        let executable = Path::new("/Users/example/bridge's $(touch nope)\".bin");
        let command = publication_command(
            executable,
            &"a".repeat(64),
            "{\"schema\":1}",
            uuid::Uuid::new_v4(),
        )?;
        assert!(command.contains("/private/var/root/.alcomd-product-worker-"));
        assert!(command.contains("/bin/cp '/Users/example/bridge'\\''s $(touch nope)\".bin'"));
        assert!(
            command
                .find("test \"${actual%% *}\"")
                .context("digest guard")?
                < command
                    .find("\"$work/worker\" --macos-publish")
                    .context("root copy invocation")?
        );
        let script = authorization_script(&command)?;
        assert!(script.contains("/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/sh -c"));
        assert!(script.ends_with("with administrator privileges"));
        assert!(shell_quote("bad\nargument").is_err());
        assert!(publication_command(executable, "unverified", "{}", uuid::Uuid::new_v4()).is_err());
        Ok(())
    }

    #[test]
    fn publication_contract_binds_objects_and_rejects_extra_operations() -> anyhow::Result<()> {
        let mut value = Publication {
            schema: 1,
            transaction_id: uuid::Uuid::new_v4(),
            stage_nonce: uuid::Uuid::new_v4(),
            owner_uid: 501,
            parent_identity: vec![1],
            stage_root_identity: vec![2],
            stage_identity: vec![3],
            product_manifest_sha256: "signed-product".into(),
        };
        validate_publication(&value, &bundle())?;
        let mut json = serde_json::to_value(&value)?;
        json["destination"] = "/tmp/arbitrary".into();
        assert!(serde_json::from_value::<Publication>(json).is_err());
        value.product_manifest_sha256 = "other-product".into();
        assert!(validate_publication(&value, &bundle()).is_err());
        value.product_manifest_sha256 = "signed-product".into();
        value.stage_identity.clear();
        assert!(validate_publication(&value, &bundle()).is_err());
        Ok(())
    }

    #[test]
    fn system_parent_requires_protected_system_ownership() {
        assert!(protected_system_parent(0, 80, 0o775));
        assert!(protected_system_parent(0, 0, 0o755));
        assert!(!protected_system_parent(501, 80, 0o775));
        assert!(!protected_system_parent(0, 20, 0o775));
        assert!(!protected_system_parent(0, 80, 0o777));
    }

    #[test]
    fn publication_recovers_rename_before_empty_root_cleanup_without_adopting_unknown_objects()
    -> anyhow::Result<()> {
        assert_eq!(
            publication_state(&[1], &[2], Some(&[1]), Some(&[2]), None)?,
            PublicationState::Pending
        );
        assert_eq!(
            publication_state(&[1], &[2], Some(&[1]), None, Some(&[2]))?,
            PublicationState::Published {
                remove_empty_root: true
            }
        );
        assert_eq!(
            publication_state(&[1], &[2], None, None, Some(&[2]))?,
            PublicationState::Published {
                remove_empty_root: false
            }
        );
        assert!(publication_state(&[1], &[2], Some(&[3]), None, Some(&[2])).is_err());
        assert!(publication_state(&[1], &[2], Some(&[1]), None, Some(&[3])).is_err());
        assert!(publication_state(&[1], &[2], Some(&[1]), Some(&[3]), Some(&[2])).is_err());
        assert!(publication_state(&[1], &[2], None, None, None).is_err());
        Ok(())
    }
}
