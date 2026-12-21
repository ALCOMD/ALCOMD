use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Mode, OFlags, fstat, openat};
use rustix::process::geteuid;

use super::{CORE_EXECUTABLE_NAME, invalid_registration};
use crate::{DataConfig, PortableImage, PortableOrigin};

pub const LINUX_UPDATER_EXECUTABLE_NAME: &str = env!("ALCOMD_UPDATER_NAME");
pub const LINUX_GUI_EXECUTABLE_NAME: &str = env!("ALCOMD_GUI_NAME");
pub const LINUX_DEB_PACKAGE_NAME: &str = env!("ALCOMD_TECHNICAL_NAME");

pub fn linux_deb_cache() -> io::Result<PathBuf> {
    if geteuid().as_raw() != 0 {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let cache = PathBuf::from("/var/cache");
    crate::unix::open_system_directory_chain(&cache)?;
    Ok(cache)
}

/// Only the system package's Core and updater may initiate a DEB handoff.
pub fn linux_deb_update_runtime(executable: &Path) -> io::Result<Option<PathBuf>> {
    let runtime = package_runtime();
    if executable != runtime.join(CORE_EXECUTABLE_NAME)
        && executable != runtime.join(LINUX_UPDATER_EXECUTABLE_NAME)
    {
        return Ok(None);
    }
    for name in [
        CORE_EXECUTABLE_NAME,
        LINUX_UPDATER_EXECUTABLE_NAME,
        LINUX_GUI_EXECUTABLE_NAME,
    ] {
        require_system_executable(&runtime.join(name))?;
    }
    Ok(Some(runtime))
}

fn package_runtime() -> PathBuf {
    package_runtime_under(Path::new("/"))
}

fn package_runtime_under(root: &Path) -> PathBuf {
    root.join("usr/lib")
        .join(LINUX_DEB_PACKAGE_NAME)
        .join("runtime")
}

/// Path of the signed runtime inside a mounted AppImage for the requested version.
pub fn linux_appimage_runtime_path(mount: &Path, version: &str) -> PathBuf {
    package_runtime_under(mount).join(version)
}

fn require_system_executable(path: &Path) -> io::Result<()> {
    open_system_file(path, true).map(drop)
}

fn open_system_file(path: &Path, executable: bool) -> io::Result<File> {
    let parent = path.parent().ok_or_else(invalid_registration)?;
    let directory = crate::unix::open_system_directory_chain(parent)?;
    let file = openat(
        &directory,
        path.file_name().ok_or_else(invalid_registration)?,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let stat = fstat(&file).map_err(io::Error::from)?;
    if stat.st_uid != 0
        || stat.st_nlink != 1
        || stat.st_mode & 0o6022 != 0
        || executable && stat.st_mode & 0o001 == 0
        || FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "untrusted system installation file",
        ));
    }
    Ok(File::from(file))
}

/// Keeps per-account migration out of the system package manager's root process.
pub fn require_unprivileged_linux_installation() -> io::Result<()> {
    if geteuid().as_raw() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "run the migration under the account that owns the data",
        ));
    }
    Ok(())
}

/// Stores only the selected image and optional launchers, separate from account data.
pub fn linux_appimage_integration_directory(config: &DataConfig) -> io::Result<PathBuf> {
    let data = crate::unix::data_directory_path(config)?;
    Ok(data.with_extension("appimage-integration"))
}

/// Returns the selected AppImage, never an extracted Core path.
pub fn registered_linux_appimage(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    if config.data_directory().is_some() || linux_deb_core_executable()?.is_some() {
        return Ok(None);
    }
    let directory = linux_appimage_integration_directory(config)?;
    let origin = match PortableOrigin::read(&directory) {
        Ok(origin) => origin,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    match origin.revalidate() {
        Ok(()) => Ok(Some(origin.image_path().to_owned())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Resolves the runtime of the executing AppImage without discovering components in a cache.
pub fn linux_mounted_appimage_runtime(executable: &Path) -> io::Result<Option<PathBuf>> {
    let (Some(mount), Some(image)) = (std::env::var_os("APPDIR"), std::env::var_os("APPIMAGE"))
    else {
        return Ok(None);
    };
    let mount = PathBuf::from(mount);
    if !mount.is_absolute() {
        return Ok(None);
    }
    let mount = std::fs::canonicalize(mount)?;
    let Some(runtime) = appimage_runtime_at(&mount, executable) else {
        return Ok(None);
    };
    PortableImage::open(Path::new(&image))?;
    crate::open_plain_file(executable)?;
    Ok(Some(runtime))
}

fn appimage_runtime_at(mount: &Path, executable: &Path) -> Option<PathBuf> {
    let runtime = linux_appimage_runtime_path(mount, env!("CARGO_PKG_VERSION"));
    (executable.parent() == Some(runtime.as_path())).then_some(runtime)
}

/// Resolves the native Linux package or mounted AppImage runtime.
pub fn linux_installation_runtime(executable: &Path, _config: &DataConfig) -> io::Result<PathBuf> {
    if let Some(runtime) = linux_mounted_appimage_runtime(executable)? {
        return Ok(runtime);
    }
    let runtime = executable.parent().ok_or_else(invalid_registration)?;
    if runtime == package_runtime() {
        require_system_executable(executable)?;
        require_system_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    } else {
        return Err(invalid_registration());
    }
    Ok(runtime.to_path_buf())
}

/// Finds Core for a protected Linux package or initialized AppImage entry point.
pub fn linux_installation_core(entry_point: &Path) -> io::Result<Option<PathBuf>> {
    let data = DataConfig::default();
    let package = package_runtime();
    let runtime = if let Some(runtime) = linux_mounted_appimage_runtime(entry_point)? {
        runtime
    } else if is_deb_entry_point(entry_point, &package)
        || entry_point == package.join(CORE_EXECUTABLE_NAME)
    {
        require_system_executable(entry_point)?;
        package
    } else {
        return Ok(None);
    };
    let core = runtime.join(CORE_EXECUTABLE_NAME);
    linux_installation_runtime(&core, &data)?;
    Ok(Some(core))
}

/// Finds the selected AppImage for updates, excluding system packages.
pub fn linux_portable_update_updater(
    entry_point: &Path,
    config: &DataConfig,
) -> io::Result<Option<PathBuf>> {
    if entry_point
        .file_name()
        .is_none_or(|name| name != CORE_EXECUTABLE_NAME && name != LINUX_UPDATER_EXECUTABLE_NAME)
        || linux_mounted_appimage_runtime(entry_point)?.is_none()
    {
        return Ok(None);
    }
    registered_linux_appimage(config)
}

fn is_deb_entry_point(entry_point: &Path, runtime: &Path) -> bool {
    entry_point == runtime.join(env!("ALCOMD_CLI_NAME"))
        || entry_point == runtime.join(LINUX_GUI_EXECUTABLE_NAME)
}

/// Locates the system package's active Core without prior account initialization.
pub fn linux_deb_core_executable() -> io::Result<Option<PathBuf>> {
    let core = package_runtime().join(CORE_EXECUTABLE_NAME);
    match require_system_executable(&core) {
        Ok(()) => Ok(Some(core)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn appimage_runtime_is_resolved_inside_the_current_mount() {
        let mount = Path::new("/tmp/.mount_中文 应用");
        let runtime = mount
            .join("usr/lib")
            .join(env!("ALCOMD_TECHNICAL_NAME"))
            .join("runtime")
            .join(env!("CARGO_PKG_VERSION"));
        assert_eq!(
            appimage_runtime_at(mount, &runtime.join(CORE_EXECUTABLE_NAME)),
            Some(runtime)
        );
        let cached = Path::new("/home/test/.cache/alcomd/runtime").join(CORE_EXECUTABLE_NAME);
        assert_eq!(appimage_runtime_at(mount, &cached), None);
    }

    #[test]
    fn deb_has_a_stable_system_runtime_path() {
        let expected = Path::new("/usr/lib")
            .join(env!("ALCOMD_TECHNICAL_NAME"))
            .join("runtime");
        assert_eq!(package_runtime(), expected);
        assert!(is_deb_entry_point(
            &expected.join(env!("ALCOMD_CLI_NAME")),
            &expected
        ));
        assert!(is_deb_entry_point(
            &expected.join(LINUX_GUI_EXECUTABLE_NAME),
            &expected
        ));
    }
}
