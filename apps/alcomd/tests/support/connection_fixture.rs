use super::*;

pub(super) struct CoreConfiguration {
    pub(super) ipc: IpcConfig,
    pub(super) client: ClientConfig,
    #[cfg(unix)]
    runtime_parent: std::path::PathBuf,
}
impl CoreConfiguration {
    pub(super) fn new() -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;

            // Reuse the CLI fixture's private, short Unix endpoint convention.
            #[cfg(target_os = "macos")]
            let base = std::path::PathBuf::from("/private/tmp");
            #[cfg(not(target_os = "macos"))]
            let base = std::env::temp_dir();
            let runtime_parent = base.join(format!(
                "ac-mcp-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4().simple()
            ));
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&runtime_parent)
                .expect("new private runtime parent");
            // Match the executable's native lookup under TMPDIR/XDG_RUNTIME_DIR.
            let runtime = runtime_parent.join("alcomd");
            Self {
                ipc: IpcConfig::isolated(runtime.clone()),
                client: ClientConfig::default()
                    .without_daemon_start()
                    .with_runtime_directory(runtime),
                runtime_parent,
            }
        }
        #[cfg(windows)]
        {
            // Windows keeps its unchanged, protected per-user endpoint.
            Self {
                ipc: IpcConfig::default(),
                client: ClientConfig::default().without_daemon_start(),
            }
        }
    }

    pub(super) fn configure_stdio(&self, command: &mut tokio::process::Command) {
        // Point the executable at the same private Unix socket as the test Core.
        #[cfg(target_os = "linux")]
        command.env("XDG_RUNTIME_DIR", &self.runtime_parent);
        #[cfg(target_os = "macos")]
        command.env("TMPDIR", &self.runtime_parent);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = command;
    }
}
#[cfg(unix)]
impl Drop for CoreConfiguration {
    fn drop(&mut self) {
        if !self.runtime_parent.exists() {
            return;
        }
        assert!(
            !self
                .runtime_parent
                .symlink_metadata()
                .expect("owned runtime metadata")
                .file_type()
                .is_symlink()
        );
        let path = self.runtime_parent.canonicalize().expect("owned runtime");
        let parent = self
            .runtime_parent
            .parent()
            .expect("runtime parent")
            .canonicalize()
            .expect("runtime base");
        assert_eq!(path.parent(), Some(parent.as_path()));
        assert!(
            path.file_name()
                .expect("runtime name")
                .to_string_lossy()
                .starts_with(&format!("ac-mcp-{}-", std::process::id()))
        );
        std::fs::remove_dir_all(path).expect("remove only owned private runtime");
    }
}
