//! Build a disposable, ordinary native executable against the test build's
//! serde_json. No package manager or network is invoked while a daemon is live.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

pub(crate) fn build_backend(source: &Path) -> PathBuf {
    static BUILT: OnceLock<Mutex<HashMap<PathBuf, PathBuf>>> = OnceLock::new();
    let mut built = BUILT
        .get_or_init(Default::default)
        .lock()
        .expect("fixture lock");
    built
        .entry(source.to_owned())
        .or_insert_with(|| {
            let executable = std::env::current_exe().expect("locate test dependencies");
            let deps = executable.parent().expect("test binary directory");
            let library = |name: &str| {
                std::fs::read_dir(deps)
                    .expect("test dependencies")
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.file_name().and_then(|n| n.to_str()).is_some_and(|file| {
                            file.starts_with(&format!("lib{name}-")) && file.ends_with(".rlib")
                        })
                    })
                    .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
                    .expect("serde_json compiled for integration tests")
            };
            let path = deps.join(format!(
                "{}-{}{}",
                source
                    .file_stem()
                    .expect("fixture source name")
                    .to_string_lossy(),
                std::process::id(),
                std::env::consts::EXE_SUFFIX
            ));
            let mut compiler = std::process::Command::new("rustc");
            if source.ends_with("unitypackage-inspector/main.rs") {
                compiler
                    .arg("--extern")
                    .arg(format!("flate2={}", library("flate2").display()));
            }
            let output = compiler
                .arg("--edition=2024")
                .arg(source)
                .arg("-L")
                .arg(format!("dependency={}", deps.display()))
                .arg("--extern")
                .arg(format!("serde_json={}", library("serde_json").display()))
                .arg("-C")
                .arg("debuginfo=0")
                .arg("-o")
                .arg(&path)
                .output()
                .expect("compile native fixture");
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            path
        })
        .clone()
}
