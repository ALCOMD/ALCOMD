//! Bounded, read-only Unity Hub executable location inspection.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::unity_registration::{self, Registration, UnityApp, UnityAppTarget};

const MAX_PATH_BYTES: usize = 4096;
const MAX_DEFAULT_CANDIDATES: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityHubPathErrorKind {
    Invalid,
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct UnityHubPathError {
    kind: UnityHubPathErrorKind,
    source: Option<std::sync::Arc<dyn std::error::Error + Send + Sync>>,
}
impl PartialEq for UnityHubPathError {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}
impl Eq for UnityHubPathError {}
#[allow(non_upper_case_globals)]
impl UnityHubPathError {
    pub const Invalid: Self = Self {
        kind: UnityHubPathErrorKind::Invalid,
        source: None,
    };
    pub const Unavailable: Self = Self {
        kind: UnityHubPathErrorKind::Unavailable,
        source: None,
    };
    pub fn kind(&self) -> UnityHubPathErrorKind {
        self.kind
    }
    fn with_source(mut self, error: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.source = Some(std::sync::Arc::new(error));
        self
    }
}
impl std::fmt::Display for UnityHubPathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.kind {
            UnityHubPathErrorKind::Invalid => "Unity Hub executable path is invalid",
            UnityHubPathErrorKind::Unavailable => "Unity Hub executable cannot be inspected",
        })
    }
}
impl std::error::Error for UnityHubPathError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|value| value as &(dyn std::error::Error + 'static))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityHubAvailability {
    Available,
    NotFound,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityHubOrigin {
    Configured,
    Discovered,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfiguredUnityHubStatus {
    Unset,
    Available,
    Invalid,
    Unavailable,
}

/// Location evidence: packaged apps may have both a display path and an activation target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnityHubInspection {
    pub status: UnityHubAvailability,
    pub source: UnityHubOrigin,
    pub path: Option<String>,
    pub registered_target: Option<String>,
    pub configured_path_status: ConfiguredUnityHubStatus,
}

/// Validates one selected path without running it or reading Hub's configuration.
pub fn normalize_unity_hub_path(path: &str) -> Result<String, UnityHubPathError> {
    if !valid_text(path) || !Path::new(path).is_absolute() {
        return Err(UnityHubPathError::Invalid);
    }
    let selected = PathBuf::from(path);
    #[cfg(target_os = "macos")]
    let selected = if selected
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
    {
        selected.join("Contents/MacOS/Unity Hub")
    } else {
        selected
    };
    let canonical = fs::canonicalize(selected).map_err(classify_io)?;
    let metadata = fs::metadata(&canonical).map_err(classify_io)?;
    if !metadata.is_file() {
        return Err(UnityHubPathError::Invalid);
    }
    #[cfg(windows)]
    if !canonical
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        return Err(UnityHubPathError::Invalid);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(UnityHubPathError::Invalid);
        }
    }
    crate::external_filesystem_path(&canonical)
        .to_str()
        .filter(|value| valid_text(value))
        .map(str::to_owned)
        .ok_or(UnityHubPathError::Invalid)
}

/// Searches the desktop registration after any explicit executable.
#[must_use]
pub fn inspect_unity_hub(configured_path: Option<&str>) -> UnityHubInspection {
    inspect_registered(configured_path, || unity_registration::query(UnityApp::Hub))
}

fn inspect_registered(
    configured_path: Option<&str>,
    query: impl FnOnce() -> Registration,
) -> UnityHubInspection {
    let mut configured_path_status = ConfiguredUnityHubStatus::Unset;
    if let Some(path) = configured_path {
        match normalize_unity_hub_path(path) {
            Ok(path) => {
                return UnityHubInspection {
                    status: UnityHubAvailability::Available,
                    source: UnityHubOrigin::Configured,
                    path: Some(path),
                    registered_target: None,
                    configured_path_status: ConfiguredUnityHubStatus::Available,
                };
            }
            Err(error) if error.kind() == UnityHubPathErrorKind::Invalid => {
                configured_path_status = ConfiguredUnityHubStatus::Invalid;
            }
            Err(_) => {
                return missing(
                    UnityHubAvailability::Unavailable,
                    ConfiguredUnityHubStatus::Unavailable,
                );
            }
        }
    }
    let registration = query();
    let mut unavailable =
        registration.unavailable || registration.targets.len() > MAX_DEFAULT_CANDIDATES;
    let mut seen = Vec::new();
    for target in registration
        .targets
        .into_iter()
        .take(MAX_DEFAULT_CANDIDATES)
    {
        let (path, registered_target) = match target {
            UnityAppTarget::Executable(candidate) => {
                if !candidate.is_absolute() || seen.contains(&candidate) {
                    continue;
                }
                seen.push(candidate.clone());
                let Some(path) = candidate.to_str() else {
                    continue;
                };
                match normalize_unity_hub_path(path) {
                    Ok(path) => (Some(path), None),
                    Err(error) if error.kind() == UnityHubPathErrorKind::Invalid => continue,
                    Err(_) => {
                        unavailable = true;
                        continue;
                    }
                }
            }
            #[cfg(windows)]
            UnityAppTarget::Msix { install_directory } => (
                install_directory
                    .as_deref()
                    .and_then(Path::to_str)
                    .filter(|value| valid_text(value))
                    .map(str::to_owned),
                Some("msix:unity-hub".to_owned()),
            ),
            #[cfg(target_os = "linux")]
            UnityAppTarget::Flatpak { launcher, user } => {
                let scope = if user { "user" } else { "system" };
                let Some(launcher) = launcher.to_str().filter(|value| valid_text(value)) else {
                    unavailable = true;
                    continue;
                };
                (None, Some(format!("flatpak:{scope}:{launcher}")))
            }
        };
        return UnityHubInspection {
            status: UnityHubAvailability::Available,
            source: UnityHubOrigin::Discovered,
            path,
            registered_target,
            configured_path_status,
        };
    }
    let status = if unavailable {
        UnityHubAvailability::Unavailable
    } else {
        UnityHubAvailability::NotFound
    };
    missing(status, configured_path_status)
}

fn missing(
    status: UnityHubAvailability,
    configured_path_status: ConfiguredUnityHubStatus,
) -> UnityHubInspection {
    UnityHubInspection {
        status,
        source: UnityHubOrigin::None,
        path: None,
        registered_target: None,
        configured_path_status,
    }
}

fn valid_text(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_PATH_BYTES
        && !value.bytes().any(|byte| byte < 32 || byte == 127)
}

fn classify_io(error: io::Error) -> UnityHubPathError {
    let classified = match error.kind() {
        io::ErrorKind::NotFound
        | io::ErrorKind::NotADirectory
        | io::ErrorKind::InvalidInput
        | io::ErrorKind::InvalidData => UnityHubPathError::Invalid,
        _ => UnityHubPathError::Unavailable,
    };
    classified.with_source(error)
}

#[cfg(test)]
fn inspect_candidates(configured_path: Option<&str>, defaults: Vec<PathBuf>) -> UnityHubInspection {
    inspect_registered(configured_path, || Registration {
        targets: defaults
            .into_iter()
            .map(UnityAppTarget::Executable)
            .collect(),
        unavailable: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "alcomd-hub-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            fs::create_dir_all(&path).expect("fixture directory");
            Self(path)
        }

        fn executable(&self, name: &str) -> PathBuf {
            let path = self.0.join(format!("{name}.exe"));
            fs::write(&path, b"not executed").expect("fixture executable");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("execute bit");
            }
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn configured_executable_wins_and_inspection_does_not_modify_it() {
        let fixture = Fixture::new();
        let configured = fixture.executable("自定义 Hub");
        let fallback = fixture.executable("fallback");
        let value = inspect_candidates(configured.to_str(), vec![fallback]);
        assert_eq!(value.status, UnityHubAvailability::Available);
        assert_eq!(value.source, UnityHubOrigin::Configured);
        assert_eq!(
            value.configured_path_status,
            ConfiguredUnityHubStatus::Available
        );
        assert_eq!(
            value.path,
            Some(normalize_unity_hub_path(configured.to_str().expect("UTF-8")).expect("valid"))
        );
        assert_eq!(
            fs::read(configured).expect("unchanged executable"),
            b"not executed"
        );
    }

    #[test]
    fn stale_configuration_falls_back_in_order_and_search_is_bounded() {
        let fixture = Fixture::new();
        let missing = fixture.0.join("missing.exe");
        let first = fixture.executable("first");
        let second = fixture.executable("second");
        let evidence = inspect_candidates(
            missing.to_str(),
            vec![missing.clone(), first.clone(), second],
        );
        assert_eq!(evidence.source, UnityHubOrigin::Discovered);
        assert_eq!(
            evidence.configured_path_status,
            ConfiguredUnityHubStatus::Invalid
        );
        assert_eq!(
            evidence.path,
            Some(normalize_unity_hub_path(first.to_str().expect("UTF-8")).expect("valid"))
        );
        let mut paths = vec![missing; MAX_DEFAULT_CANDIDATES];
        paths.push(first);
        assert_eq!(
            inspect_candidates(None, paths).status,
            UnityHubAvailability::Unavailable
        );
    }

    #[test]
    fn unreadable_registration_is_not_an_absent_installation() {
        let value = inspect_registered(None, || Registration {
            targets: Vec::new(),
            unavailable: true,
        });
        assert_eq!(value.status, UnityHubAvailability::Unavailable);
        assert!(value.path.is_none());
        assert!(value.registered_target.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn msix_display_directory_follows_registration_without_changing_the_activation_target() {
        for directory in [
            Some(r"D:\Apps\UnityTechnologies.UnityHub_4.0.2.65535_x64__2vrhnee42bhxm"),
            Some(r"E:\Apps\UnityTechnologies.UnityHub_4.0.3.65535_x64__2vrhnee42bhxm"),
            None,
        ] {
            let value = inspect_registered(None, || Registration {
                targets: vec![UnityAppTarget::Msix {
                    install_directory: directory.map(PathBuf::from),
                }],
                unavailable: false,
            });
            assert_eq!(value.status, UnityHubAvailability::Available);
            assert_eq!(value.source, UnityHubOrigin::Discovered);
            assert_eq!(value.path.as_deref(), directory);
            assert_eq!(value.registered_target.as_deref(), Some("msix:unity-hub"));
        }
    }

    #[test]
    fn invalid_paths_never_become_available() {
        let fixture = Fixture::new();
        for path in [
            "",
            "relative.exe",
            "a\0.exe",
            &"x".repeat(MAX_PATH_BYTES + 1),
        ] {
            assert_eq!(
                normalize_unity_hub_path(path),
                Err(UnityHubPathError::Invalid)
            );
        }
        assert_eq!(
            normalize_unity_hub_path(fixture.0.to_str().expect("UTF-8")),
            Err(UnityHubPathError::Invalid)
        );
        assert_eq!(
            inspect_candidates(None, vec![]),
            missing(
                UnityHubAvailability::NotFound,
                ConfiguredUnityHubStatus::Unset
            )
        );
    }

    #[test]
    fn unreadable_metadata_is_not_classified_as_an_absent_or_invalid_path() {
        let source = classify_io(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "isolated metadata denial",
        ));
        assert_eq!(
            std::error::Error::source(&source)
                .expect("actual metadata cause")
                .to_string(),
            "isolated metadata denial"
        );
        assert_eq!(
            classify_io(io::Error::from(io::ErrorKind::PermissionDenied)),
            UnityHubPathError::Unavailable
        );
        assert_eq!(
            classify_io(io::Error::from(io::ErrorKind::Other)),
            UnityHubPathError::Unavailable
        );
        assert_eq!(
            classify_io(io::Error::from(io::ErrorKind::NotFound)),
            UnityHubPathError::Invalid
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_hub_path_is_readable_and_keeps_the_same_file_identity() {
        let fixture = Fixture::new();
        let selected = fixture.executable("中文 Hub");
        let canonical = fs::canonicalize(&selected).expect("canonical fixture");
        let normalized =
            normalize_unity_hub_path(selected.to_str().expect("UTF-8")).expect("valid Hub");
        assert!(!normalized.starts_with(r"\\?\"));
        assert_eq!(fs::canonicalize(&normalized).expect("same file"), canonical);
        assert_eq!(
            normalize_unity_hub_path(canonical.to_str().expect("UTF-8")),
            Ok(normalized)
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_requires_exe_extension() {
        let fixture = Fixture::new();
        let path = fixture.0.join("hub.txt");
        fs::write(&path, b"text").expect("file");
        assert_eq!(
            normalize_unity_hub_path(path.to_str().expect("UTF-8")),
            Err(UnityHubPathError::Invalid)
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_requires_execute_permission_and_resolves_symlink() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let fixture = Fixture::new();
        let executable = fixture.executable("hub");
        let alias = fixture.0.join("alias");
        symlink(&executable, &alias).expect("symlink");
        assert_eq!(
            normalize_unity_hub_path(alias.to_str().expect("UTF-8")),
            normalize_unity_hub_path(executable.to_str().expect("UTF-8"))
        );
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o600))
            .expect("no execute bit");
        assert_eq!(
            normalize_unity_hub_path(executable.to_str().expect("UTF-8")),
            Err(UnityHubPathError::Invalid)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_bundle_resolves_to_hub_executable() {
        let fixture = Fixture::new();
        let bundle = fixture.0.join("Unity Hub.app");
        let executable = bundle.join("Contents/MacOS/Unity Hub");
        fs::create_dir_all(executable.parent().expect("parent")).expect("bundle");
        fs::write(&executable, b"not executed").expect("file");
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).expect("execute bit");
        assert_eq!(
            normalize_unity_hub_path(bundle.to_str().expect("UTF-8")),
            normalize_unity_hub_path(executable.to_str().expect("UTF-8"))
        );
    }
}
