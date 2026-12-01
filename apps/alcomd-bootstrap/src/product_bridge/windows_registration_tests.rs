use super::*;
use std::ffi::OsStr;

struct Fixture {
    root: PathBuf,
    runtime: PathBuf,
}

impl Fixture {
    fn new() -> anyhow::Result<Self> {
        let root = resolve_plain_storage_directory(&std::env::temp_dir())?.0.join(format!(
            "alcomd-bridge-registration-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir(&root)?;
        let runtime = root.join("installed runtime");
        fs::create_dir(&runtime)?;
        Ok(Self { root, runtime })
    }

    fn manifest(&self, bytes: &[u8]) -> anyhow::Result<()> {
        fs::write(
            self.runtime.join(alcomd_updater::distribution::MANIFEST_NAME),
            bytes,
        )?;
        Ok(())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn registration_uses_only_the_bounded_authenticated_manifest_source() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let source = "1".repeat(40);
    let bytes = serde_json::to_vec(&serde_json::json!({"sourceCommit": source}))?;
    fixture.manifest(&bytes)?;
    let expected = digest(&bytes);
    let limit = bytes.len().try_into()?;
    // Production obtains this digest only after the complete release verifier
    // authenticates the installed runtime and binds it to the embedded product.
    assert_eq!(
        installed_source_commit(&fixture.runtime, &expected, limit)?,
        source
    );
    assert!(installed_source_commit(&fixture.runtime, &expected, limit - 1).is_err());

    fixture.manifest(br#"{"sourceCommit":"another product"}"#)?;
    let error = installed_source_commit(&fixture.runtime, &expected, limit)
        .expect_err("changed manifest must never supply a registration source");
    assert!(error.to_string().contains("changed after verification"));
    fixture.manifest(b"not JSON")?;
    let error = installed_source_commit(&fixture.runtime, &expected, limit)
        .expect_err("digest binding must precede parsing");
    assert!(error.to_string().contains("changed after verification"));
    Ok(())
}

#[test]
fn registration_invokes_the_existing_account_command_in_the_verified_runtime() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let bootstrap = fixture
        .runtime
        .join(alcomd_platform::WINDOWS_BOOTSTRAP_EXECUTABLE_NAME);
    let source = "2".repeat(40);
    let command = windows_registration_command(&bootstrap, &fixture.runtime, &source);
    assert_eq!(command.get_program(), bootstrap.as_os_str());
    assert_eq!(command.get_current_dir(), Some(fixture.runtime.as_path()));
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            OsStr::new("register-installed-core"),
            OsStr::new("--source-sha"),
            OsStr::new(&source)
        ]
    );
    assert!(command.get_envs().any(|(name, value)| {
        name == OsStr::new("ALCOMD_MCP_CLIENT_CREDENTIAL") && value.is_none()
    }));
    Ok(())
}

#[test]
fn registration_must_name_the_same_runtime_object() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let (runtime, identity) = resolve_plain_storage_directory(&fixture.runtime)?;
    let core = runtime.join(alcomd_platform::CORE_EXECUTABLE_NAME);
    verify_registered_runtime(&runtime, &identity, &core)?;

    let other = fixture.root.join("another runtime");
    fs::create_dir(&other)?;
    assert!(
        verify_registered_runtime(
            &runtime,
            &identity,
            &other.join(alcomd_platform::CORE_EXECUTABLE_NAME)
        )
        .is_err()
    );

    fs::rename(&runtime, fixture.root.join("previous runtime"))?;
    fs::create_dir(&runtime)?;
    assert!(verify_registered_runtime(&runtime, &identity, &core).is_err());
    Ok(())
}
