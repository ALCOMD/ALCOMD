use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use alcomd_application::{
    M3Error, M3ErrorCode, OperationId, ProjectObservation, VpmInitializationAdapter,
};

use crate::{VpmReader, project_create::VPM_MANIFEST};

const MANIFEST_NAME: &str = "vpm-manifest.json";

impl VpmInitializationAdapter for VpmReader {
    fn initialize_vpm_manifest(&self, project: &ProjectObservation) -> Result<(), M3Error> {
        initialize_vpm_manifest(project)
    }
}

fn initialize_vpm_manifest(project: &ProjectObservation) -> Result<(), M3Error> {
    let project_path = Path::new(&project.root_path);
    let root = project_root(project_path, &project.path_identity_key)?;
    let packages = root.join("Packages");
    let (packages, identity) = match alcomd_platform::resolve_plain_project_directory(&packages) {
        Ok(directory) => directory,
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => {
            return initialize_missing_packages(project, &root, &packages);
        }
        Err(cause) => return Err(filesystem_error(&packages, cause)),
    };
    let target = packages.join(MANIFEST_NAME);
    if manifest_already_published(&target)? {
        sync_directory(&packages)?;
        return sync_directory(&root);
    }

    let staging = packages.join(format!(".alcomd-vpm-{}.tmp", OperationId::new()));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(|cause| filesystem_error(&staging, cause))?;
    let publish = (|| {
        write_manifest(file, &staging)?;
        let (current_path, current_identity) =
            packages_directory(project_path, &project.path_identity_key)?;
        if current_path != packages || current_identity != identity {
            return Err(M3Error::new(M3ErrorCode::ProjectNotFound));
        }
        alcomd_platform::publish_path_no_replace(&staging, &target)
            .map_err(|cause| filesystem_error(&target, cause))?;
        sync_directory(&packages)
    })();
    if publish.is_err()
        && packages_directory(project_path, &project.path_identity_key)
            .is_ok_and(|(path, key)| path == packages && key == identity)
    {
        let _ = fs::remove_file(&staging);
    }
    publish
}

fn packages_directory(path: &Path, expected: &[u8]) -> Result<(PathBuf, Vec<u8>), M3Error> {
    let packages = project_root(path, expected)?.join("Packages");
    alcomd_platform::resolve_plain_project_directory(&packages)
        .map_err(|cause| filesystem_error(&packages, cause))
}

fn project_root(path: &Path, expected: &[u8]) -> Result<PathBuf, M3Error> {
    let (root, identity) = alcomd_platform::resolve_plain_project_directory(path)
        .map_err(|cause| filesystem_error(path, cause))?;
    if identity != expected {
        return Err(M3Error::new(M3ErrorCode::ProjectNotFound));
    }
    Ok(root)
}

fn initialize_missing_packages(
    project: &ProjectObservation,
    root: &Path,
    packages: &Path,
) -> Result<(), M3Error> {
    let project_path = Path::new(&project.root_path);
    require_current_directory(project_path, &project.path_identity_key, root)?;
    let staging = root.join(format!(".alcomd-vpm-{}.tmp", OperationId::new()));
    fs::create_dir(&staging).map_err(|cause| filesystem_error(&staging, cause))?;
    let (staging, staging_identity) = alcomd_platform::resolve_plain_project_directory(&staging)
        .map_err(|cause| filesystem_error(&staging, cause))?;
    let manifest = staging.join(MANIFEST_NAME);
    let result = (|| {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&manifest)
            .map_err(|cause| filesystem_error(&manifest, cause))?;
        write_manifest(file, &manifest)?;
        sync_directory(&staging)?;
        require_current_directory(project_path, &project.path_identity_key, root)?;
        require_current_directory(&staging, &staging_identity, &staging)?;
        alcomd_platform::publish_path_no_replace(&staging, packages)
            .map_err(|cause| filesystem_error(packages, cause))?;
        sync_directory(root)
    })();
    if result.is_err()
        && require_current_directory(project_path, &project.path_identity_key, root).is_ok()
        && require_current_directory(&staging, &staging_identity, &staging).is_ok()
    {
        let _ = fs::remove_file(&manifest);
        let _ = fs::remove_dir(&staging);
    }
    result
}

fn require_current_directory(
    path: &Path,
    expected: &[u8],
    expected_path: &Path,
) -> Result<(), M3Error> {
    if project_root(path, expected)? != expected_path {
        return Err(M3Error::new(M3ErrorCode::ProjectNotFound));
    }
    Ok(())
}

fn write_manifest(mut file: fs::File, path: &Path) -> Result<(), M3Error> {
    file.write_all(VPM_MANIFEST)
        .and_then(|()| file.sync_all())
        .map_err(|cause| filesystem_error(path, cause))
}

fn manifest_already_published(path: &Path) -> Result<bool, M3Error> {
    if let Err(cause) = fs::symlink_metadata(path) {
        return if cause.kind() == io::ErrorKind::NotFound {
            Ok(false)
        } else {
            Err(filesystem_error(path, cause))
        };
    }
    let (file, _) =
        alcomd_platform::open_plain_file(path).map_err(|cause| filesystem_error(path, cause))?;
    let mut bytes = Vec::with_capacity(VPM_MANIFEST.len());
    file.take((VPM_MANIFEST.len() + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|cause| filesystem_error(path, cause))?;
    if bytes != VPM_MANIFEST {
        return Err(M3Error::new(M3ErrorCode::InvalidInput));
    }
    Ok(true)
}

fn sync_directory(path: &Path) -> Result<(), M3Error> {
    alcomd_platform::sync_directory(path).map_err(|cause| filesystem_error(path, cause))
}

fn filesystem_error(path: &Path, cause: io::Error) -> M3Error {
    M3Error::new(M3ErrorCode::ProjectInaccessible)
        .with_path(path.display().to_string())
        .with_source(cause)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcomd_application::{M3ReadAdapter, ProjectDiscoveryMode};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("alcomd-vpm-init-{}", OperationId::new()));
            fs::create_dir(&root).expect("fixture root");
            fs::create_dir(root.join("ProjectSettings")).expect("project settings directory");
            fs::create_dir(root.join("Packages")).expect("package directory");
            fs::write(
                root.join("ProjectSettings/ProjectVersion.txt"),
                b"m_EditorVersion: 2022.3.22f1\n",
            )
            .expect("editor version");
            Self(root)
        }

        async fn observe(&self) -> ProjectObservation {
            VpmReader::new()
                .expect("reader")
                .inspect_project(
                    self.0.display().to_string(),
                    ProjectDiscoveryMode::ExactRoot,
                )
                .await
                .expect("project observation")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn initializes_only_the_vpm_manifest_and_preserves_another_publication() {
        let fixture = Fixture::new();
        let packages = fixture.0.join("Packages");
        let avatars = packages.join("com.vrchat.avatars");
        let target = packages.join("vpm-manifest.json");
        let upm = br#"{"dependencies":{"com.vrchat.avatars":"file:com.vrchat.avatars"}}"#;
        let sdk = br#"{"name":"com.vrchat.avatars","version":"3.10.6"}"#;
        fs::write(packages.join("manifest.json"), upm).expect("UPM manifest");
        fs::write(packages.join("packages-lock.json"), b"{}").expect("UPM lock");
        fs::create_dir(&avatars).expect("SDK directory");
        fs::write(avatars.join("package.json"), sdk).expect("SDK manifest");
        let project = fixture.observe().await;

        initialize_vpm_manifest(&project).expect("initialize VPM");
        initialize_vpm_manifest(&project).expect("retry before registration commit");
        assert_eq!(fs::read(&target).expect("VPM manifest"), VPM_MANIFEST);
        assert_eq!(fs::read(packages.join("manifest.json")).expect("UPM"), upm);
        assert_eq!(
            fs::read(packages.join("packages-lock.json")).expect("lock"),
            b"{}"
        );
        assert_eq!(fs::read(avatars.join("package.json")).expect("SDK"), sdk);
        assert_eq!(fs::read_dir(&packages).expect("packages").count(), 4);

        fs::write(&target, b"{}\n").expect("separately written manifest");
        assert_eq!(
            initialize_vpm_manifest(&project)
                .expect_err("existing manifest")
                .code(),
            M3ErrorCode::InvalidInput,
        );
        assert_eq!(fs::read(&target).expect("existing bytes"), b"{}\n");
    }

    #[tokio::test]
    async fn rejects_a_changed_project_identity() {
        let fixture = Fixture::new();
        let mut project = fixture.observe().await;
        project.path_identity_key.clear();
        assert_eq!(
            initialize_vpm_manifest(&project)
                .expect_err("changed project")
                .code(),
            M3ErrorCode::ProjectNotFound,
        );
        assert_eq!(
            fs::read_dir(fixture.0.join("Packages"))
                .expect("packages")
                .count(),
            0,
        );
    }

    #[tokio::test]
    async fn initializes_a_project_without_a_packages_directory() {
        let fixture = Fixture::new();
        let packages = fixture.0.join("Packages");
        fs::remove_dir(&packages).expect("remove empty fixture directory");
        fs::write(
            fixture.0.join("ProjectSettings/ProjectVersion.txt"),
            b"m_EditorVersion: 5.6.7f1\n",
        )
        .expect("older editor version");
        let project = fixture.observe().await;
        assert_eq!(
            project.upm_manifest,
            alcomd_application::ManifestState::Missing
        );
        assert_eq!(
            project.project_type,
            alcomd_application::ProjectType::Unknown
        );

        initialize_vpm_manifest(&project).expect("initialize without Packages");
        initialize_vpm_manifest(&project).expect("retry before registration commit");

        assert_eq!(
            fs::read(packages.join(MANIFEST_NAME)).expect("VPM manifest"),
            VPM_MANIFEST
        );
        assert_eq!(fs::read_dir(&packages).expect("packages").count(), 1);
        assert_eq!(fs::read_dir(&fixture.0).expect("project root").count(), 2);
    }

    #[test]
    fn detects_a_replaced_staging_directory_at_the_same_path() {
        let fixture = Fixture::new();
        let root = fixture.0.canonicalize().expect("canonical fixture root");
        let staging = root.join("stage");
        fs::create_dir(&staging).expect("staging directory");
        let (path, identity) =
            alcomd_platform::resolve_plain_project_directory(&staging).expect("staging identity");
        require_current_directory(&path, &identity, &path).expect("same directory");

        fs::rename(&staging, root.join("original-stage")).expect("move original directory");
        fs::create_dir(&staging).expect("replacement directory");
        assert_eq!(
            require_current_directory(&path, &identity, &path)
                .expect_err("substituted directory")
                .code(),
            M3ErrorCode::ProjectNotFound,
        );
    }
}
