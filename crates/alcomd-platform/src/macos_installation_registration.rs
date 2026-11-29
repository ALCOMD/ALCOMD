use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use objc2_foundation::{NSBundle, NSString};
use rustix::fs::{AtFlags, Dir, RenameFlags, statat};
use rustix::io::Errno;

use super::{
    CORE_EXECUTABLE_NAME, core_installation_registration, invalid_registration,
    open_file_with_protected_parent, open_registration, read_runtime_directory,
    require_same_unix_registration, validate_core_executable, write_unix_registration,
};
use crate::DataConfig;
use crate::unix::{open_macos_bundle_directory_chain, validate_absolute_runtime_path};

const BUNDLE_CONTENTS: &str = concat!(env!("ALCOMD_INSTALL_DIRECTORY"), ".app/Contents");
const BUNDLE_ID: &str = env!("ALCOMD_BUNDLE_ID");
const GUI_ENTRY: &str = concat!(
    env!("ALCOMD_INSTALL_DIRECTORY"),
    ".app/Contents/MacOS/",
    env!("ALCOMD_GUI_NAME")
);
const RUNTIME_DIRECTORY: &str = "Resources/runtime";
const BOOTSTRAP_NAME: &str = env!("ALCOMD_BOOTSTRAP_NAME");
pub const MACOS_GUI_EXECUTABLE_NAME: &str = env!("ALCOMD_GUI_NAME");

fn bundle_contents(runtime: &Path) -> Option<&Path> {
    let parent = runtime.parent()?;
    let contents = parent.parent()?.parent()?;
    (parent.ends_with(RUNTIME_DIRECTORY) && contents.ends_with(BUNDLE_CONTENTS)).then_some(contents)
}

fn check_installed_location(contents: &Path) -> io::Result<()> {
    // The persistent pointer requires a copied application bundle.
    if contents.starts_with("/Volumes")
        || contents.starts_with("/System/Volumes/Data/Volumes")
        || contents.starts_with("/private/var/folders")
            && contents
                .iter()
                .any(|component| component == "AppTranslocation")
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "copy the application to a protected installation location first",
        ));
    }
    Ok(())
}

fn validate_bundle_executable(path: &Path) -> io::Result<()> {
    open_file_with_protected_parent(path, true, true, open_macos_bundle_directory_chain).map(drop)
}

pub(super) fn validate_registered_executable(path: &Path) -> io::Result<()> {
    if let Some(contents) = path.parent().and_then(bundle_contents) {
        check_installed_location(contents)?;
        validate_bundle_executable(path)
    } else {
        validate_core_executable(path)
    }
}

/// Locates the current versioned runtime from its protected Bootstrap or Core executable.
pub fn macos_installation_runtime(executable: &Path) -> io::Result<PathBuf> {
    let executable = validate_absolute_runtime_path(executable)?;
    let runtime = executable.parent().ok_or_else(invalid_registration)?;
    let contents = bundle_contents(runtime).ok_or_else(invalid_registration)?;
    check_installed_location(contents)?;
    if runtime.file_name() != Some(OsStr::new(env!("CARGO_PKG_VERSION")))
        || !matches!(
            executable.file_name().and_then(OsStr::to_str),
            Some(CORE_EXECUTABLE_NAME | BOOTSTRAP_NAME)
        )
    {
        return Err(invalid_registration());
    }
    validate_bundle_runtime(contents, runtime)?;
    Ok(runtime.to_path_buf())
}

fn validate_bundle_runtime(contents: &Path, runtime: &Path) -> io::Result<()> {
    validate_bundle_executable(&contents.join("MacOS").join(MACOS_GUI_EXECUTABLE_NAME))?;
    validate_bundle_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    validate_bundle_executable(&runtime.join(BOOTSTRAP_NAME))
}

/// Resolves Bootstrap for the official GUI inside the packaged Apple Silicon application.
pub fn macos_installation_bootstrap(entry_point: &Path) -> io::Result<Option<PathBuf>> {
    if !entry_point.ends_with(GUI_ENTRY) {
        return Ok(None);
    }
    let entry_point = validate_absolute_runtime_path(entry_point)?;
    let contents = entry_point
        .parent()
        .and_then(Path::parent)
        .ok_or_else(invalid_registration)?;
    let bootstrap = contents
        .join(RUNTIME_DIRECTORY)
        .join(env!("CARGO_PKG_VERSION"))
        .join(BOOTSTRAP_NAME);
    macos_installation_runtime(&bootstrap)?;
    Ok(Some(bootstrap))
}

/// Locates the copied DMG application and its Bootstrap before account initialization.
pub fn macos_external_core_bootstrap() -> io::Result<Option<PathBuf>> {
    external_bundle_bootstrap(&Path::new("/Applications").join(BUNDLE_CONTENTS))
}

fn external_bundle_bootstrap(contents: &Path) -> io::Result<Option<PathBuf>> {
    match open_macos_bundle_directory_chain(contents) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let bundle = contents.parent().ok_or_else(invalid_registration)?;
    let bundle = bundle.to_str().ok_or_else(invalid_registration)?;
    open_file_with_protected_parent(
        &contents.join("Info.plist"),
        false,
        true,
        open_macos_bundle_directory_chain,
    )?;
    let matches_identity = objc2::rc::autoreleasepool(|_| {
        NSBundle::bundleWithPath(&NSString::from_str(bundle))
            .and_then(|bundle| bundle.bundleIdentifier())
            .is_some_and(|identifier| identifier.isEqualToString(&NSString::from_str(BUNDLE_ID)))
    });
    if !matches_identity {
        return Err(invalid_registration());
    }
    let runtime = discover_bundle_runtime(&contents.join(RUNTIME_DIRECTORY))?;
    validate_bundle_runtime(contents, &runtime)?;
    Ok(Some(runtime.join(BOOTSTRAP_NAME)))
}

fn discover_bundle_runtime(parent: &Path) -> io::Result<PathBuf> {
    const MAX_RUNTIME_ENTRIES: usize = 32;
    let directory = open_macos_bundle_directory_chain(parent)?;
    let mut selected = None;
    for (index, entry) in Dir::read_from(&directory)
        .map_err(io::Error::from)?
        .enumerate()
    {
        if index >= MAX_RUNTIME_ENTRIES {
            return Err(invalid_registration());
        }
        let entry = entry.map_err(io::Error::from)?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if release_version(name).is_none() {
            continue;
        }
        if selected.is_some() {
            return Err(invalid_registration());
        }
        selected = Some(parent.join(name));
    }
    selected.ok_or_else(invalid_registration)
}

fn release_version(name: &str) -> Option<semver::Version> {
    let version = name.parse::<semver::Version>().ok()?;
    (version.major == 4 && version.build.is_empty() && version.to_string() == name)
        .then_some(version)
}

/// Checks whether this app already owns the current user's Core registration.
pub fn check_macos_core_registration(config: &DataConfig, runtime: &Path) -> io::Result<bool> {
    Ok(matches!(
        inspect_registration(config, runtime)?,
        Registration::Current
    ))
}

enum Registration {
    Missing,
    Current,
    Replaced { file: File, runtime: PathBuf },
}

fn inspect_registration(config: &DataConfig, runtime: &Path) -> io::Result<Registration> {
    let registration = core_installation_registration(config)?;
    let file = match open_registration(&registration) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Registration::Missing),
        Err(error) => return Err(error),
    };
    let registered = read_runtime_directory(&file)?;
    if registered == runtime {
        validate_bundle_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
        return Ok(Registration::Current);
    }
    if replaced_runtime_is_absent(&registered, runtime)? {
        return Ok(Registration::Replaced {
            file,
            runtime: registered,
        });
    }
    Err(different_installation())
}

fn different_installation() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Core registration belongs to another installed runtime",
    )
}

fn replaced_runtime_is_absent(previous: &Path, selected: &Path) -> io::Result<bool> {
    let Some(parent) = selected.parent() else {
        return Ok(false);
    };
    if previous.parent() != Some(parent) {
        return Ok(false);
    }
    let runtime_version = |path: &Path| release_version(path.file_name()?.to_str()?);
    let (Some(previous_version), Some(selected_version)) =
        (runtime_version(previous), runtime_version(selected))
    else {
        return Ok(false);
    };
    if !selected_version.cmp_precedence(&previous_version).is_gt() {
        return Ok(false);
    }
    let parent = open_macos_bundle_directory_chain(parent)?;
    match statat(
        &parent,
        previous.file_name().ok_or_else(invalid_registration)?,
        AtFlags::SYMLINK_NOFOLLOW,
    ) {
        Err(Errno::NOENT) => Ok(true),
        Ok(_) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Publishes the protected app runtime after Core has initialized under its instance lock.
pub fn publish_macos_core_registration(config: &DataConfig, runtime: &Path) -> io::Result<()> {
    let runtime = macos_installation_runtime(&runtime.join(CORE_EXECUTABLE_NAME))?;
    match inspect_registration(config, &runtime)? {
        Registration::Current => Ok(()),
        Registration::Missing => {
            write_unix_registration(config, &runtime, |_, _| Ok(RenameFlags::NOREPLACE))
        }
        Registration::Replaced {
            file,
            runtime: previous,
        } => {
            let registration = core_installation_registration(config)?;
            write_unix_registration(config, &runtime, |directory, name| {
                if !replaced_runtime_is_absent(&previous, &runtime)? {
                    return Err(different_installation());
                }
                require_same_unix_registration(&registration, directory, name, &file, &previous)?;
                Ok(RenameFlags::empty())
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};

    fn prepare_bundle(root: &Path) -> io::Result<(PathBuf, PathBuf)> {
        let contents = root.join(BUNDLE_CONTENTS);
        let entry = contents.join("MacOS").join(MACOS_GUI_EXECUTABLE_NAME);
        let runtime = contents
            .join(RUNTIME_DIRECTORY)
            .join(env!("CARGO_PKG_VERSION"));
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(entry.parent().ok_or_else(invalid_registration)?)?;
        builder.create(&runtime)?;
        fs::write(
            contents.join("Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
<key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string>
<key>CFBundleExecutable</key><string>{MACOS_GUI_EXECUTABLE_NAME}</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict>
</plist>
"#
            ),
        )?;
        for path in [
            &entry,
            &runtime.join(BOOTSTRAP_NAME),
            &runtime.join(CORE_EXECUTABLE_NAME),
        ] {
            fs::write(path, b"test entry point")?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        Ok((entry, runtime))
    }

    #[test]
    fn bundle_bootstrap_and_account_registration_preserve_existing_owner() -> io::Result<()> {
        let root = std::env::temp_dir()
            .canonicalize()?
            .join(format!("alcomd-bundle-registration-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        let (gui, runtime) = prepare_bundle(&root.join("first copy"))?;
        let (_, other) = prepare_bundle(&root.join("other copy"))?;
        let data_path = root.join("data");
        fs::DirBuilder::new().mode(0o700).create(&data_path)?;
        let data = DataConfig::isolated(data_path);

        let runtime_parent = runtime.parent().ok_or_else(invalid_registration)?;
        let contents = bundle_contents(&runtime).ok_or_else(invalid_registration)?;
        assert_eq!(
            external_bundle_bootstrap(contents)?,
            Some(runtime.join(BOOTSTRAP_NAME))
        );
        let extra_release = runtime_parent.join("4.18.2");
        fs::create_dir(&extra_release)?;
        assert!(external_bundle_bootstrap(contents).is_err());
        fs::remove_dir(extra_release)?;

        assert_eq!(
            macos_installation_bootstrap(&root.join(MACOS_GUI_EXECUTABLE_NAME))?,
            None
        );
        let bootstrap = runtime.join(BOOTSTRAP_NAME);
        assert_eq!(macos_installation_bootstrap(&gui)?, Some(bootstrap.clone()));
        fs::set_permissions(&bootstrap, fs::Permissions::from_mode(0o770))?;
        assert_eq!(
            macos_installation_bootstrap(&gui)
                .expect_err("group-writable bootstrap")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::set_permissions(&bootstrap, fs::Permissions::from_mode(0o700))?;
        fs::remove_file(&bootstrap)?;
        std::os::unix::fs::symlink(other.join(BOOTSTRAP_NAME), &bootstrap)?;
        assert!(macos_installation_bootstrap(&gui).is_err());
        fs::remove_file(&bootstrap)?;
        fs::write(&bootstrap, b"test entry point")?;
        fs::set_permissions(&bootstrap, fs::Permissions::from_mode(0o700))?;

        assert!(!check_macos_core_registration(&data, &runtime)?);
        assert_eq!(crate::registered_core_executable(&data)?, None);
        publish_macos_core_registration(&data, &runtime)?;
        let record = core_installation_registration(&data)?;
        let identity = crate::file_identity_key(&record)?;
        publish_macos_core_registration(&data, &runtime)?;
        assert_eq!(crate::file_identity_key(&record)?, identity);
        let core = runtime.join(CORE_EXECUTABLE_NAME);
        assert_eq!(
            crate::registered_core_executable(&data)?,
            Some(core.clone())
        );
        assert_eq!(
            publish_macos_core_registration(&data, &other)
                .expect_err("another owner")
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        fs::remove_file(&core)?;
        assert_eq!(
            crate::registered_core_executable(&data)
                .expect_err("stale registration")
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert!(publish_macos_core_registration(&data, &other).is_err());
        assert_eq!(crate::file_identity_key(&record)?, identity);
        fs::write(&core, b"test entry point")?;
        fs::set_permissions(&core, fs::Permissions::from_mode(0o700))?;
        let previous = runtime.with_file_name("4.0.0-0");
        fs::write(&record, format!("{}\n", previous.display()))?;
        fs::create_dir(&previous)?;
        assert!(publish_macos_core_registration(&data, &runtime).is_err());
        fs::remove_dir(&previous)?;
        std::os::unix::fs::symlink(&other, &previous)?;
        assert!(publish_macos_core_registration(&data, &runtime).is_err());
        fs::remove_file(&previous)?;
        assert!(!check_macos_core_registration(&data, &runtime)?);
        publish_macos_core_registration(&data, &runtime)?;
        assert_eq!(crate::registered_core_executable(&data)?, Some(core));
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn refuses_to_register_a_disk_image_or_app_translocation() {
        for parent in [
            "/Volumes/ALCOMD",
            "/System/Volumes/Data/Volumes/ALCOMD",
            "/private/var/folders/aa/bb/T/AppTranslocation/random/d",
        ] {
            assert_eq!(
                check_installed_location(&Path::new(parent).join(BUNDLE_CONTENTS))
                    .expect_err("ephemeral app path")
                    .kind(),
                io::ErrorKind::PermissionDenied
            );
        }
    }
}
