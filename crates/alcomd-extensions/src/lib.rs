//! Extension runtime.
//!
//! Manifest validation, permissions, lifecycle, data isolation, and host capabilities.

mod engine;
mod host_protocol;
mod json;
mod localization;
mod package;
mod remote;

pub use engine::ExtensionEngine;
pub use host_protocol::*;
pub use package::{
    ExtensionManifest, ManifestUi, PackageError, PackageErrorCode, VerifiedExtensionPackage,
    extract_extension_package, inspect_extension_directory, inspect_extension_package,
    inspect_extension_package_with_archive_digest, open_verified_ordinary_archive,
    valid_extension_id, valid_resource_archive_path,
};

/// Stable crate identifier used by scaffold checks.
pub const CRATE_NAME: &str = "alcomd-extensions";
