use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString};

use super::{CORE_EXECUTABLE_NAME, invalid_registration};

const BUNDLE_ID: &str = env!("ALCOMD_BUNDLE_ID");
const RUNTIME_DIRECTORY: &str = "Resources/runtime";
pub const MACOS_GUI_EXECUTABLE_NAME: &str = env!("ALCOMD_GUI_NAME");

fn app_contents(path: &Path) -> bool {
    path.file_name() == Some(OsStr::new("Contents"))
        && path.parent().and_then(Path::extension) == Some(OsStr::new("app"))
}

fn bundle_contents(entry: &Path) -> Option<&Path> {
    let directory = entry.parent()?;
    let contents = if directory.file_name() == Some(OsStr::new("MacOS")) {
        if entry.file_name() != Some(OsStr::new(MACOS_GUI_EXECUTABLE_NAME)) {
            return None;
        }
        directory.parent()?
    } else {
        let contents = directory.parent()?.parent()?;
        if directory != contents.join(RUNTIME_DIRECTORY) {
            return None;
        }
        contents
    };
    app_contents(contents).then_some(contents)
}

fn discover_bundle_core(contents: &Path) -> io::Result<PathBuf> {
    let bundle = contents.parent().ok_or_else(invalid_registration)?;
    let bundle = bundle.to_str().ok_or_else(invalid_registration)?;
    crate::open_plain_file(&contents.join("Info.plist"))?;
    let matches_identity = objc2::rc::autoreleasepool(|_| {
        NSBundle::bundleWithPath(&NSString::from_str(bundle))
            .and_then(|bundle| bundle.bundleIdentifier())
            .is_some_and(|identifier| identifier.isEqualToString(&NSString::from_str(BUNDLE_ID)))
    });
    if !matches_identity {
        return Err(invalid_registration());
    }
    crate::open_plain_file(&contents.join("MacOS").join(MACOS_GUI_EXECUTABLE_NAME))?;
    let core = contents.join(RUNTIME_DIRECTORY).join(CORE_EXECUTABLE_NAME);
    crate::open_plain_file(&core)?;
    Ok(core)
}

/// Finds a shipped component relative to the actual bundle. Finder owns replacing the bundle.
pub fn macos_installation_runtime(executable: &Path) -> io::Result<PathBuf> {
    let contents = bundle_contents(executable).ok_or_else(invalid_registration)?;
    discover_bundle_core(contents)?;
    crate::open_plain_file(executable)?;
    Ok(contents.join(RUNTIME_DIRECTORY))
}

/// Resolves the Core next to the running product component, regardless of bundle name or location.
pub fn macos_installation_core(entry_point: &Path) -> io::Result<Option<PathBuf>> {
    bundle_contents(entry_point)
        .map(discover_bundle_core)
        .transpose()
}

/// Looks up the installed application by its permanent native identity, not a per-account Core pointer.
pub fn macos_external_core_executable() -> io::Result<Option<PathBuf>> {
    let bundle = objc2::rc::autoreleasepool(|_| {
        let url = NSWorkspace::sharedWorkspace()
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(BUNDLE_ID))?;
        Some(PathBuf::from(url.path()?.to_string()))
    });
    let Some(bundle) = bundle else {
        return Ok(None);
    };
    let contents = bundle.join("Contents");
    if !app_contents(&contents) {
        return Err(invalid_registration());
    }
    match discover_bundle_core(&contents) {
        Ok(core) => Ok(Some(core)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_renamed_bundles_and_rejects_non_bundle_layouts() {
        let contents = Path::new("/Users/test/测试 安装/Personal Copy.app/Contents");
        let gui = contents.join("MacOS").join(MACOS_GUI_EXECUTABLE_NAME);
        let core = contents.join(RUNTIME_DIRECTORY).join(CORE_EXECUTABLE_NAME);
        assert_eq!(bundle_contents(&gui), Some(contents));
        assert_eq!(bundle_contents(&core), Some(contents));
        assert_eq!(
            bundle_contents(
                &contents
                    .join("Resources/runtime/4.0.0")
                    .join(CORE_EXECUTABLE_NAME)
            ),
            None
        );
        assert_eq!(
            bundle_contents(Path::new("/tmp/Contents/MacOS/alcomd-gui")),
            None
        );
    }
}
