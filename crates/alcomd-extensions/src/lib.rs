//! Extension runtime.
//!
//! Validated package content, installation and native backend selection.

mod engine;
mod json;
mod localization;
mod package;
mod remote;

pub use engine::ExtensionEngine;
pub use package::{
    CURRENT_TARGET, ExtensionManifest, ManifestUi, PackageError, PackageErrorCode,
    VerifiedExtensionPackage, extract_extension_package, inspect_extension_directory,
    inspect_extension_package, open_verified_ordinary_archive, valid_extension_id,
    valid_resource_archive_path,
};

/// Stable crate identifier used by scaffold checks.
pub const CRATE_NAME: &str = "alcomd-extensions";
