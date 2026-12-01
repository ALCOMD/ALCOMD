use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::mpsc;
use std::time::Duration;

struct Fixture {
    root: PathBuf,
    data: alcomd_platform::DataConfig,
    runtime: PathBuf,
    registration: PathBuf,
}

impl Fixture {
    fn new() -> anyhow::Result<Self> {
        let root = fs::canonicalize(std::env::temp_dir())?.join(format!(
            "alcomd-bridge-registration-{}",
            uuid::Uuid::new_v4()
        ));
        private_directory(&root)?;
        let data_path = root.join("data");
        private_directory(&data_path)?;
        let data = alcomd_platform::DataConfig::isolated(data_path);
        let runtime = Self::runtime(&root.join("runtime"))?;
        let registration = alcomd_platform::core_installation_registration(&data)?;
        Ok(Self {
            root,
            data,
            runtime,
            registration,
        })
    }

    fn runtime(path: &Path) -> anyhow::Result<PathBuf> {
        private_directory(path)?;
        let executable = path.join(alcomd_platform::CORE_EXECUTABLE_NAME);
        // The readiness check must only inspect this file, never execute a Core.
        fs::write(&executable, b"inert Core registration fixture")?;
        fs::set_permissions(executable, fs::Permissions::from_mode(0o700))?;
        Ok(path.to_owned())
    }

    fn register(&self, runtime: &Path) -> anyhow::Result<()> {
        publish_bytes(
            &self.registration,
            format!("{}\n", runtime.display()).as_bytes(),
            false,
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn verified_portable_runtime_waits_for_the_exact_core_registration() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    assert!(!alcomd_platform::check_linux_core_registration(
        &fixture.data,
        &fixture.runtime
    )?);
    assert!(!fixture.registration.exists());
    let data = fixture.data.clone();
    let runtime = fixture.runtime.clone();
    let (verified_send, verified_receive) = mpsc::channel();
    let (completed_send, completed_receive) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        let mut first = true;
        let result = wait_for_portable_core_registration(&data, &runtime, || {
            // Isolate the already successful signature check at this boundary.
            // Production always supplies the real verify_runtime closure.
            if first {
                verified_send.send(()).expect("observe verified runtime");
                first = false;
            }
            Ok(())
        });
        completed_send
            .send(result)
            .expect("observe readiness result");
    });
    verified_receive.recv_timeout(Duration::from_secs(5))?;
    let premature = completed_receive.recv_timeout(Duration::from_millis(100));
    assert!(
        matches!(premature, Err(mpsc::RecvTimeoutError::Timeout)),
        "a verified runtime without Core registration is not installed yet: {premature:?}"
    );
    assert!(!fixture.registration.exists());
    fixture.register(&fixture.runtime)?;
    completed_receive.recv_timeout(Duration::from_secs(5))??;
    waiter.join().expect("readiness worker");
    assert!(alcomd_platform::check_linux_core_registration(
        &fixture.data,
        &fixture.runtime
    )?);
    Ok(())
}

#[test]
fn portable_readiness_rejects_registration_owned_by_another_runtime() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let other = Fixture::runtime(&fixture.root.join("another-runtime"))?;
    fixture.register(&other)?;
    let error = wait_for_portable_core_registration(&fixture.data, &fixture.runtime, || Ok(()))
        .expect_err("another runtime must not become a successful readiness result");
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(ErrorKind::AlreadyExists)
    );
    Ok(())
}

#[test]
fn portable_readiness_rejects_linked_registration_and_runtime() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let record = fixture.root.join("registration-target");
    publish_bytes(
        &record,
        format!("{}\n", fixture.runtime.display()).as_bytes(),
        false,
    )?;
    symlink(&record, &fixture.registration)?;
    assert!(
        wait_for_portable_core_registration(&fixture.data, &fixture.runtime, || Ok(())).is_err()
    );

    fs::remove_file(&fixture.registration)?;
    let alias = fixture.root.join("runtime-alias");
    symlink(&fixture.runtime, &alias)?;
    fixture.register(&alias)?;
    assert!(wait_for_portable_core_registration(&fixture.data, &alias, || Ok(())).is_err());
    Ok(())
}

#[test]
fn portable_readiness_rechecks_registration_drift_and_executable_permissions() -> anyhow::Result<()>
{
    let fixture = Fixture::new()?;
    fixture.register(&fixture.runtime)?;
    assert!(alcomd_platform::check_linux_core_registration(
        &fixture.data,
        &fixture.runtime
    )?);
    let other = Fixture::runtime(&fixture.root.join("another-runtime"))?;
    let error = wait_for_portable_core_registration(&fixture.data, &fixture.runtime, || {
        // Replace the real registration after verification and before readiness.
        fs::remove_file(&fixture.registration)?;
        fixture.register(&other)?;
        Ok(())
    })
    .expect_err("registration drift must be rejected by the platform reader");
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(ErrorKind::AlreadyExists)
    );
    fs::remove_file(&fixture.registration)?;
    fixture.register(&fixture.runtime)?;
    fs::set_permissions(
        fixture.runtime.join(alcomd_platform::CORE_EXECUTABLE_NAME),
        fs::Permissions::from_mode(0o777),
    )?;
    let error = wait_for_portable_core_registration(&fixture.data, &fixture.runtime, || Ok(()))
        .expect_err("a drifted executable must not become ready");
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(ErrorKind::PermissionDenied)
    );
    Ok(())
}
