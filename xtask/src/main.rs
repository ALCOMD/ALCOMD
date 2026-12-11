use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

mod distribution;
mod release_catalog;

const LICENSE: &str = "AGPL-3.0-only";
const FORBIDDEN_PRODUCTION_TOKENS: &[&str] = &["com.cqmhv.", "CQMHV", "alcomd3-mcp", "ALCOMD3.exe"];
const PRODUCTION_ROOTS: &[&str] = &["apps", "crates", "extensions", "packages", "sdk"];
const REQUIRED_PATHS: &[&str] = &[
    "AGENTS.md",
    "LICENSE",
    "Cargo.lock",
    "package-lock.json",
    "alcomd.product.toml",
    "feature-parity.toml",
    "docs/architecture/ALCOMD-V4.md",
    "docs/exec-plans/M0-bootstrap.md",
    "apps/alcomd",
    "apps/alcomd-gui",
    "apps/alcomd-cli",
    "apps/alcomd-mcp",
    "apps/alcomd-updater",
    "extensions/first-party/alcomd-extension-discord",
];

type Member = (&'static str, &'static str, &'static [&'static str]);

const MEMBERS: &[Member] = &[
    (
        "apps/alcomd",
        "alcomd",
        &[
            "alcomd-application",
            "alcomd-extensions",
            "alcomd-import",
            "alcomd-platform",
            "alcomd-protocol",
            "alcomd-store",
            "alcomd-updater",
            "alcomd-vpm",
        ],
    ),
    (
        "apps/alcomd-cli",
        "alcomd-cli",
        &["alcomd-client", "alcomd-protocol"],
    ),
    (
        "apps/alcomd-mcp",
        "alcomd-mcp",
        &["alcomd-client", "alcomd-protocol"],
    ),
    ("apps/alcomd-api", "alcomd-api", &["alcomd-client"]),
    (
        "apps/alcomd-extension-host",
        "alcomd-extension-host",
        &["alcomd-application", "alcomd-extensions"],
    ),
    (
        "apps/alcomd-updater",
        "alcomd-updater",
        &["alcomd-platform"],
    ),
    (
        "apps/alcomd-gui/src-tauri",
        "alcomd-gui",
        &[
            "alcomd-client",
            "alcomd-platform",
            "alcomd-protocol",
            "alcomd-updater",
        ],
    ),
    ("crates/alcomd-domain", "alcomd-domain", &[]),
    (
        "crates/alcomd-application",
        "alcomd-application",
        &["alcomd-domain"],
    ),
    ("crates/alcomd-protocol", "alcomd-protocol", &[]),
    (
        "crates/alcomd-client",
        "alcomd-client",
        &["alcomd-platform", "alcomd-protocol"],
    ),
    (
        "crates/alcomd-store",
        "alcomd-store",
        &["alcomd-application", "alcomd-platform"],
    ),
    ("crates/alcomd-platform", "alcomd-platform", &[]),
    (
        "crates/alcomd-vpm",
        "alcomd-vpm",
        &["alcomd-application", "alcomd-domain", "alcomd-platform"],
    ),
    (
        "crates/alcomd-extensions",
        "alcomd-extensions",
        &["alcomd-application", "alcomd-platform"],
    ),
    ("crates/alcomd-import", "alcomd-import", &[]),
    ("crates/alcomd-testing", "alcomd-testing", &[]),
    (
        "migrations/v3/app/alcomd-importer",
        "alcomd-importer",
        &[
            "alcomd-client",
            "alcomd-domain",
            "alcomd-import",
            "alcomd-platform",
            "alcomd-protocol",
            "alcomd-vpm",
        ],
    ),
    ("xtask", "xtask", &["alcomd-platform", "alcomd-updater"]),
];

#[derive(Deserialize)]
struct ProductConfig {
    product: Product,
    identity: Identity,
    windows_msix: distribution::msix::Identity,
    binaries: Binaries,
    formats: Formats,
}

#[derive(Deserialize)]
struct Formats {
    repository_list_extension: String,
    template_extension: String,
    extension_extension: String,
}

impl Formats {
    fn desktop_extensions(&self) -> [&str; 5] {
        [
            &self.repository_list_extension,
            &self.template_extension,
            &self.extension_extension,
            "alcomrepositories",
            "alcomtemplate",
        ]
    }
}

#[derive(Deserialize)]
struct Product {
    family_name: String,
    technical_name: String,
    display_name: String,
    publisher_name: String,
    homepage_url: String,
    version: String,
}

#[derive(Deserialize)]
struct Identity {
    bundle_identifier: String,
    windows_aumid: String,
    windows_app_id: String,
    windows_msi_upgrade_code: String,
    uri_scheme: String,
    data_directory: String,
    install_directory: String,
    linux_desktop_id: String,
}

#[derive(Deserialize)]
struct Binaries {
    daemon: String,
    gui: String,
    cli: String,
    mcp: String,
    api: String,
    extension_host: String,
    updater: String,
    importer: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let command = env::args().nth(1).unwrap_or_else(|| "check".to_owned());
    let root = workspace_root();

    match command.as_str() {
        "check" => check(&root),
        "tree" => print_tree(&root),
        "component" => encode_component(),
        "dist" => Ok(distribution::run(&root)?),
        "release-catalog" => Ok(release_catalog::run(&root)?),
        other => Err(format!("unknown xtask command: {other}").into()),
    }
}

/// Development packaging only: the encoder validates the component before creating a new file.
fn encode_component() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let mut args = env::args().skip(2);
    let input = args
        .next()
        .ok_or("usage: cargo xtask component <core.wasm> <new-component.wasm>")?;
    let output = args.next().ok_or("missing component output path")?;
    if args.next().is_some() {
        return Err("unexpected component argument".into());
    }
    let bytes = fs::read(input)?;
    let component = wit_component::ComponentEncoder::default()
        .module(&bytes)?
        .validate(true)
        .encode()?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output)?;
    if let Err(error) = file.write_all(&component).and_then(|()| file.sync_all()) {
        drop(file);
        // Only this invocation's exclusively-created output can be removed.
        let _ = fs::remove_file(&output);
        return Err(error.into());
    }
    Ok(())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask must be directly under the workspace root")
        .to_path_buf()
}

fn check(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut errors = Vec::new();
    for relative in REQUIRED_PATHS {
        if !root.join(relative).exists() {
            errors.push(format!("missing required path: {relative}"));
        }
    }

    let product: ProductConfig = read_toml(&root.join("alcomd.product.toml"))?;
    check_product(&product, &mut errors);
    check_workspace(root, &mut errors)?;
    check_derived_identity(root, &product, &mut errors)?;
    check_unsafe_boundary(root, &mut errors)?;
    check_builtin_templates(root, &mut errors)?;
    let python = if cfg!(windows) { "python" } else { "python3" };
    if !Command::new(python)
        .arg(root.join("scripts/check-first-release-contracts.py"))
        .current_dir(root)
        .status()?
        .success()
    {
        errors.push("first-release contract registry check failed".to_owned());
    }
    if !Command::new(python)
        .arg(root.join("scripts/generate-project-tool-schemas.py"))
        .arg("--check")
        .current_dir(root)
        .status()?
        .success()
    {
        errors.push("MCP project tool schemas differ from the native contracts".to_owned());
    }
    if !Command::new(python)
        .arg(root.join("scripts/derive-mcp-schemas.py"))
        .args(["specs/mcp/operations-v1.bindings.json", "--check"])
        .current_dir(root)
        .status()?
        .success()
    {
        errors.push("MCP operation tool schemas differ from the native contracts".to_owned());
    }

    for relative in PRODUCTION_ROOTS {
        scan_forbidden_tokens(&root.join(relative), &mut errors)?;
    }

    if errors.is_empty() {
        println!("ALCOMD repository checks passed.");
        return Ok(());
    }
    for error in &errors {
        eprintln!("error: {error}");
    }
    Err(format!("{} repository check(s) failed", errors.len()).into())
}

fn check_builtin_templates(
    root: &Path,
    errors: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    for (kind, name) in [("avatars", "VRChat Avatars"), ("worlds", "VRChat Worlds")] {
        let path = root.join(format!("specs/templates/vrchat-{kind}.json"));
        let package = format!("com.vrchat.{kind}");
        let locked = serde_json::Map::from_iter([
            (package.clone(), serde_json::json!("3.4.2")),
            ("com.vrchat.base".to_owned(), serde_json::json!("3.4.2")),
        ]);
        let expected = serde_json::json!({
            "id": format!("com.vrclearn.alcomd.templates.vrchat.{kind}"),
            "name": name,
            "packageId": package,
            "variants": [
                {"editorVersion": "6000.0.67f1", "lockedVersions": {}},
                {"editorVersion": "2022.3.22f1", "lockedVersions": {}},
                {"editorVersion": "2019.4.31f1", "lockedVersions": locked}
            ]
        });
        let declaration: serde_json::Value = read_json(&path)?;
        if declaration != expected {
            errors.push(format!(
                "builtin project template declaration differs: {kind}"
            ));
        }
    }
    Ok(())
}

fn check_unsafe_boundary(
    root: &Path,
    errors: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    const APPROVED: &[&str] = &[
        // App Model: application identity, bounded package presence, registered activation.
        "crates/alcomd-platform/src/windows_app_identity.rs",
        "crates/alcomd-platform/src/windows_store_installation.rs",
        // Windows Installer and App Model inventory, verified uninstall and conflict UI.
        "crates/alcomd-platform/src/windows_install_conflicts.rs",
        // Native setup UI, bounded registry reads and current process elevation queries.
        "crates/alcomd-platform/src/windows_installation_ui.rs",
        // Installer diagnostics: enumerate and query process images with read-only access.
        "crates/alcomd-platform/src/windows_installation_processes.rs",
        // Registry: read-only registration lookup and ownership-checked VCC opt-out.
        "crates/alcomd-platform/src/windows_url_handler.rs",
        "crates/alcomd-platform/src/windows_security.rs",
        // Desktop association fallback on macOS 11: one read-only Launch Services lookup.
        "crates/alcomd-platform/src/macos_launch_services.rs",
        // Load the installed bundle's Sparkle controller on the Cocoa main thread.
        "crates/alcomd-platform/src/macos_updates.rs",
        "crates/alcomd-platform/src/windows_known_folder.rs",
        "crates/alcomd-platform/src/windows_file_identity.rs",
        // H3: bounded read-only version.dll adapter; every unsafe block is documented.
        "crates/alcomd-platform/src/windows_unity_version.rs",
        // M7: Windows-owned event, process and window handles stay in the native adapter.
        "crates/alcomd-platform/src/windows_unity_window.rs",
        // M9: outbound named-pipe peer, process token, and Authenticode inspection.
        "crates/alcomd-platform/src/windows_local_ipc.rs",
        // Windows file publication, deletion through a verified handle, and maintenance leases.
        "crates/alcomd-platform/src/windows_file_publish.rs",
        "crates/alcomd-platform/src/credential_vault/windows.rs",
    ];
    let unsafe_word = ["un", "safe"].concat();
    let allowance = format!("allow({unsafe_word}_code)");
    for approved in APPROVED {
        let approved_path = root.join(approved);
        let approved_content = fs::read_to_string(&approved_path)?;
        if !approved_content.contains(&format!("#![{allowance}]")) {
            errors.push(format!(
                "{approved} must contain the approved crate-local unsafe allowance"
            ));
        }
    }

    let nested_worktrees = registered_nested_worktrees(root)?;
    scan_rust_sources(root, root, &nested_worktrees, APPROVED, errors)?;

    let platform_manifest: toml::Value =
        read_toml(&root.join("crates/alcomd-platform/Cargo.toml"))?;
    if platform_manifest["lints"]["rust"]["unsafe_code"].as_str() != Some("deny") {
        errors.push("alcomd-platform must set unsafe_code = \"deny\"".to_owned());
    }
    if platform_manifest["lints"]["clippy"]["undocumented_unsafe_blocks"].as_str() != Some("deny") {
        errors.push("alcomd-platform must deny undocumented unsafe blocks".to_owned());
    }
    Ok(())
}

fn registered_nested_worktrees(
    root: &Path,
) -> Result<BTreeSet<PathBuf>, Box<dyn std::error::Error>> {
    let worktree_parents = [Path::new(".local/worktrees"), Path::new(".local/parity")];
    let mut nested = BTreeSet::new();
    if !root.join(".git").exists() || !worktree_parents.iter().any(|dir| root.join(dir).is_dir()) {
        return Ok(nested);
    }

    let listing = Command::new("git")
        .args([
            "--no-optional-locks",
            "worktree",
            "list",
            "--porcelain",
            "-z",
        ])
        .current_dir(root)
        .output()?;
    if !listing.status.success() {
        return Err("could not enumerate this checkout's registered worktrees".into());
    }
    let canonical_root = fs::canonicalize(root)?;
    for field in listing.stdout.split(|byte| *byte == 0) {
        let Some(path) = field.strip_prefix(b"worktree ") else {
            continue;
        };
        let path = Path::new(std::str::from_utf8(path)?);
        let path = match fs::canonicalize(path) {
            Ok(path) => path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if let Ok(relative) = path.strip_prefix(&canonical_root)
            && relative
                .parent()
                .is_some_and(|dir| worktree_parents.contains(&dir))
            && path.join(".git").is_file()
        {
            nested.insert(relative.to_owned());
        }
    }
    Ok(nested)
}

fn scan_rust_sources(
    root: &Path,
    path: &Path,
    nested_worktrees: &BTreeSet<PathBuf>,
    approved: &[&str],
    errors: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    if path.is_dir() {
        if nested_worktrees.contains(path.strip_prefix(root)?) {
            return Ok(());
        }
        for entry in fs::read_dir(path)? {
            let child = entry?.path();
            let name = child
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or_default();
            if !matches!(name, "target" | "node_modules" | ".git") {
                scan_rust_sources(root, &child, nested_worktrees, approved, errors)?;
            }
        }
        return Ok(());
    }
    if path.extension().and_then(OsStr::to_str) != Some("rs") {
        return Ok(());
    }

    let relative = path
        .strip_prefix(root)?
        .to_string_lossy()
        .replace('\\', "/");
    let content = fs::read_to_string(path)?;
    let unsafe_word = ["un", "safe"].concat();
    let contains_allow = content.contains(&format!("allow({unsafe_word}_code)"));
    let unsafe_tokens =
        ["{", "fn ", "impl ", "trait "].map(|suffix| format!("{unsafe_word} {suffix}"));
    let contains_boundary_token = unsafe_tokens.iter().any(|token| content.contains(token));
    if !approved.contains(&relative.as_str()) && contains_allow {
        errors.push(format!(
            "unsafe_code allowance outside approved file: {relative}"
        ));
    }
    if !approved.contains(&relative.as_str()) && contains_boundary_token {
        errors.push(format!("unsafe Rust outside approved file: {relative}"));
    }
    Ok(())
}

fn check_product(product: &ProductConfig, errors: &mut Vec<String>) {
    #[cfg(windows)]
    if let Err(error) = product.windows_msix.validate(false) {
        errors.push(format!("invalid frozen Microsoft Store identity: {error}"));
    }

    let values = [
        (
            "family_name",
            product.product.family_name.as_str(),
            "ALCOMD",
        ),
        (
            "technical_name",
            product.product.technical_name.as_str(),
            "alcomd",
        ),
        (
            "display_name",
            product.product.display_name.as_str(),
            "ALCOMD3",
        ),
        (
            "publisher_name",
            product.product.publisher_name.as_str(),
            "VRCLearn",
        ),
        (
            "bundle_identifier",
            product.identity.bundle_identifier.as_str(),
            "com.vrclearn.alcomd",
        ),
        (
            "windows_aumid",
            product.identity.windows_aumid.as_str(),
            "vrclearn.ALCOMD",
        ),
        (
            "windows_app_id",
            product.identity.windows_app_id.as_str(),
            "{D8D9EB1C-93FA-48FD-8D83-3AD9F28028B4}",
        ),
        (
            "windows_msi_upgrade_code",
            product.identity.windows_msi_upgrade_code.as_str(),
            "{C0E62520-DFA0-55F9-9EB6-6F60A7D729AC}",
        ),
        ("uri_scheme", product.identity.uri_scheme.as_str(), "alcomd"),
        (
            "data_directory",
            product.identity.data_directory.as_str(),
            "ALCOMD",
        ),
        ("daemon binary", product.binaries.daemon.as_str(), "alcomd"),
        ("GUI binary", product.binaries.gui.as_str(), "alcomd-gui"),
        ("CLI binary", product.binaries.cli.as_str(), "alcomd-cli"),
        ("MCP binary", product.binaries.mcp.as_str(), "alcomd-mcp"),
        ("API binary", product.binaries.api.as_str(), "alcomd-api"),
        (
            "extension host binary",
            product.binaries.extension_host.as_str(),
            "alcomd-extension-host",
        ),
        (
            "updater binary",
            product.binaries.updater.as_str(),
            "alcomd-updater",
        ),
        (
            "migration binary",
            product.binaries.importer.as_str(),
            "alcomd-importer",
        ),
    ];
    for (label, actual, expected) in values {
        if actual != expected {
            errors.push(format!(
                "product {label} differs: expected {expected:?}, found {actual:?}"
            ));
        }
    }
}

fn check_workspace(
    root: &Path,
    errors: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let cargo: toml::Value = read_toml(&root.join("Cargo.toml"))?;
    let actual_members = cargo["workspace"]["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect::<BTreeSet<_>>();
    let expected_members = MEMBERS
        .iter()
        .map(|(path, _, _)| *path)
        .collect::<BTreeSet<_>>();
    if actual_members != expected_members {
        errors.push("Cargo workspace members do not match the M0 skeleton".to_owned());
    }

    for (path, expected_name, expected_local_dependencies) in MEMBERS {
        let manifest: toml::Value = read_toml(&root.join(path).join("Cargo.toml"))?;
        let actual_name = manifest["package"]["name"].as_str();
        if actual_name != Some(expected_name) {
            errors.push(format!(
                "{path} package name differs: expected {expected_name:?}, found {actual_name:?}"
            ));
        }

        let actual_local_dependencies = manifest
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .map(|dependencies| {
                dependencies
                    .keys()
                    .filter(|name| name.starts_with("alcomd-"))
                    .map(String::as_str)
                    .collect::<BTreeSet<_>>()
            })
            .unwrap_or_default();
        let expected = expected_local_dependencies
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if actual_local_dependencies != expected {
            errors.push(format!(
                "{path} local dependencies differ: expected {expected:?}, found {actual_local_dependencies:?}"
            ));
        }

        if *path == "apps/alcomd" {
            let feature = manifest
                .get("features")
                .and_then(|features| features.get("state-initializer"))
                .and_then(toml::Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(toml::Value::as_str)
                        .collect::<BTreeSet<_>>()
                })
                .unwrap_or_default();
            let required = [
                "dep:alcomd-import",
                "dep:uuid",
                "alcomd-vpm/migration-templates",
            ]
            .into_iter()
            .collect();
            if feature != required
                || manifest
                    .get("features")
                    .and_then(|features| features.get("default"))
                    .is_some()
            {
                errors.push(
                    "state initialization must remain an explicit non-default build feature"
                        .to_owned(),
                );
            }
            for dependency in ["alcomd-import", "uuid"] {
                if manifest["dependencies"][dependency]
                    .get("optional")
                    .and_then(toml::Value::as_bool)
                    != Some(true)
                {
                    errors.push(format!(
                        "state initializer dependency {dependency} must be optional"
                    ));
                }
            }
            if manifest["dependencies"]["alcomd-updater"]
                .get("optional")
                .and_then(toml::Value::as_bool)
                == Some(true)
            {
                errors.push("Core must verify its installed payload in ordinary builds".to_owned());
            }
            let initializer = manifest
                .get("bin")
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .find(|binary| {
                    binary.get("name").and_then(toml::Value::as_str)
                        == Some("alcomd-state-initializer")
                });
            if initializer
                .and_then(|binary| binary.get("required-features"))
                .and_then(toml::Value::as_array)
                .is_none_or(|features| {
                    features.len() != 1 || features[0].as_str() != Some("state-initializer")
                })
            {
                errors.push(
                    "state initializer must not be built with the ordinary product".to_owned(),
                );
            }
        }

        if *path == "crates/alcomd-domain" {
            let actual_dependencies = manifest
                .get("dependencies")
                .and_then(toml::Value::as_table)
                .map(|dependencies| {
                    dependencies
                        .keys()
                        .map(String::as_str)
                        .collect::<BTreeSet<_>>()
                })
                .unwrap_or_default();
            let allowed_dependencies = ["semver", "serde", "uuid"]
                .into_iter()
                .collect::<BTreeSet<_>>();
            if actual_dependencies != allowed_dependencies {
                errors.push(format!(
                    "{path} dependencies differ: expected {allowed_dependencies:?}, found {actual_dependencies:?}"
                ));
            }
        }
    }
    Ok(())
}

fn check_derived_identity(
    root: &Path,
    product: &ProductConfig,
    errors: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let tauri: serde_json::Value =
        read_json(&root.join("apps/alcomd-gui/src-tauri/tauri.conf.json"))?;
    let tauri_values = [
        ("/productName", product.product.display_name.as_str()),
        ("/version", product.product.version.as_str()),
        ("/identifier", product.identity.bundle_identifier.as_str()),
        ("/mainBinaryName", product.binaries.gui.as_str()),
        ("/bundle/publisher", product.product.publisher_name.as_str()),
        ("/bundle/homepage", product.product.homepage_url.as_str()),
    ];
    for (pointer, expected) in tauri_values {
        if tauri.pointer(pointer).and_then(serde_json::Value::as_str) != Some(expected) {
            errors.push(format!(
                "Tauri {pointer} does not match alcomd.product.toml"
            ));
        }
    }

    let root_package: serde_json::Value = read_json(&root.join("package.json"))?;
    let gui_package: serde_json::Value = read_json(&root.join("apps/alcomd-gui/package.json"))?;
    let npm_values = [
        (
            root_package.get("name").and_then(serde_json::Value::as_str),
            format!("{}-workspace", product.product.technical_name),
            "root npm package name",
        ),
        (
            root_package
                .get("version")
                .and_then(serde_json::Value::as_str),
            product.product.version.clone(),
            "root npm package version",
        ),
        (
            gui_package.get("name").and_then(serde_json::Value::as_str),
            format!("@{}/gui", product.product.technical_name),
            "GUI npm package name",
        ),
        (
            gui_package
                .get("version")
                .and_then(serde_json::Value::as_str),
            product.product.version.clone(),
            "GUI npm package version",
        ),
    ];
    for (actual, expected, label) in npm_values {
        if actual != Some(expected.as_str()) {
            errors.push(format!("{label} does not match alcomd.product.toml"));
        }
    }

    let relative = "extensions/first-party/alcomd-extension-discord/package.json";
    let manifest: serde_json::Value = read_json(&root.join(relative))?;
    let expected_id = format!("{}-discord-presence", product.identity.bundle_identifier);
    if manifest["id"].as_str() != Some(&expected_id) {
        errors.push(format!("{relative} ID does not match alcomd.product.toml"));
    }
    if manifest["author"]["name"].as_str() != Some(product.product.publisher_name.as_str()) {
        errors.push(format!(
            "{relative} publisher does not match alcomd.product.toml"
        ));
    }
    if manifest["license"].as_str() != Some(LICENSE) {
        errors.push(format!("{relative} must use {LICENSE}"));
    }

    let identity_tokens = [
        (
            "crates/alcomd-platform/src/windows.rs",
            format!(r"\\.\pipe\{}.", product.identity.windows_aumid),
        ),
        (
            "crates/alcomd-platform/src/windows.rs",
            format!(r"Local\{}.", product.identity.windows_aumid),
        ),
        (
            "packages/alcomd-ui/src/index.ts",
            format!("productFamily = \"{}\"", product.product.family_name),
        ),
        (
            "packages/alcomd-ui/src/index.ts",
            format!("technicalName = \"{}\"", product.product.technical_name),
        ),
        (
            "crates/alcomd-protocol/src/lib.rs",
            format!("PRODUCT_FAMILY: &str = \"{}\"", product.product.family_name),
        ),
        (
            "crates/alcomd-protocol/src/lib.rs",
            format!(
                "TECHNICAL_NAME: &str = \"{}\"",
                product.product.technical_name
            ),
        ),
    ];
    for (relative, token) in identity_tokens {
        if !fs::read_to_string(root.join(relative))?.contains(&token) {
            errors.push(format!(
                "{relative} does not contain derived identity {token:?}"
            ));
        }
    }
    Ok(())
}

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, Box<dyn std::error::Error>> {
    Ok(toml::from_str(&fs::read_to_string(path)?)?)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, Box<dyn std::error::Error>> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn scan_forbidden_tokens(
    path: &Path,
    errors: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let child = entry?.path();
            let name = child
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or_default();
            if !matches!(name, "target" | "node_modules" | "dist" | ".git") {
                scan_forbidden_tokens(&child, errors)?;
            }
        }
    } else if is_text_file(path) {
        let content = fs::read_to_string(path)?;
        for token in FORBIDDEN_PRODUCTION_TOKENS {
            if content.contains(token) {
                errors.push(format!(
                    "forbidden legacy production token `{token}` in {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

fn is_text_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(OsStr::to_str),
        Some(
            "rs" | "toml"
                | "json"
                | "ts"
                | "tsx"
                | "js"
                | "jsx"
                | "css"
                | "html"
                | "md"
                | "yml"
                | "yaml"
        )
    )
}

fn print_tree(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", root.display());
    for relative in REQUIRED_PATHS {
        let marker = if root.join(relative).exists() {
            "ok"
        } else {
            "missing"
        };
        println!("  [{marker}] {relative}");
    }
    Ok(())
}
