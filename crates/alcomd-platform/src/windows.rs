use std::io;
use std::os::windows::io::AsRawHandle;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
};
use windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;

use crate::{BindError, DataConfig, IpcConfig};

#[path = "windows_core_installation.rs"]
pub(super) mod core_installation;
#[path = "windows_file_identity.rs"]
mod file_identity;
#[path = "windows_file_publish.rs"]
mod file_publish;
#[path = "windows_known_folder.rs"]
mod known_folder;
#[path = "windows_local_ipc.rs"]
mod local_ipc;
pub(crate) use local_ipc::executable_path;
#[path = "windows_installation_ui.rs"]
mod installation_ui;
pub mod mcp_credentials;
#[path = "windows_security.rs"]
mod security;

pub use installation_ui::{
    confirm_windows_installation, notify_windows_installation,
    read_windows_installation_registry_string, windows_process_is_elevated,
};

pub use file_identity::{WindowsFileIdentity, file_identity, file_link_count};
pub(crate) use file_identity::{file_identity_from_file, is_volume_root};
pub(crate) use file_publish::{delete_open_file, lock_file_byte, publish_path_no_replace};
pub(crate) use known_folder::{ComInitializationGuard, system_directory};
pub(crate) use local_ipc::verify_publisher as verify_program_publisher;
pub use security::{
    CoreProcess, bind_extension_process, clear_desktop_user_data, spawn_core_process,
    spawn_packaged_core_process, start_core_process, start_packaged_core_process,
};

/// Returns the SID from the calling process's Windows account token.
pub fn windows_current_account_sid() -> io::Result<String> {
    security::current_user_sid_string()
}

/// Coordinates the current user's native clients while one launches Core.
pub struct CoreStartupGuard {
    _lock: security::WindowsInstanceGuard,
}

impl CoreStartupGuard {
    /// Claims the launch attempt or observes another client already launching.
    pub fn try_acquire() -> io::Result<Option<Self>> {
        let sid = security::current_user_sid_string()?;
        let name = format!(r"Local\{}.{sid}.startup-v1", env!("ALCOMD_BUNDLE_ID"));
        match security::acquire_instance_mutex(&name) {
            Ok(lock) => Ok(Some(Self { _lock: lock })),
            Err(BindError::AlreadyRunning) => Ok(None),
            Err(BindError::Io(error)) => Err(error),
        }
    }
}

/// A connected Windows Named Pipe endpoint.
pub enum IpcStream {
    Server(NamedPipeServer),
    Client(NamedPipeClient),
}

/// Process-lifetime ownership acquired before the authoritative store opens.
pub struct DaemonInstance {
    endpoint: String,
    instance: security::WindowsInstanceGuard,
}

impl DaemonInstance {
    /// Acquires the current-user named mutex without publishing a pipe endpoint.
    pub fn acquire(config: &IpcConfig) -> Result<Self, BindError> {
        let sid = ipc_scope(config)?;
        let endpoint = format!(r"\\.\pipe\vrclearn.ALCOMD.{sid}.rpc-v1");
        let mutex_name = format!(r"Local\vrclearn.ALCOMD.{sid}.daemon-v1");
        let instance = security::acquire_instance_mutex(&mutex_name)?;
        Ok(Self { endpoint, instance })
    }

    /// Publishes the first secure pipe after store initialization and recovery.
    pub fn bind(self) -> Result<IpcListener, BindError> {
        let mut options = ServerOptions::new();
        options
            .first_pipe_instance(true)
            .reject_remote_clients(true);
        let next = security::create_secure_pipe(&options, &self.endpoint)?;
        Ok(IpcListener {
            endpoint: self.endpoint,
            next,
            _instance: self.instance,
        })
    }
}

impl AsyncRead for IpcStream {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Server(stream) => Pin::new(stream).poll_read(context, buffer),
            Self::Client(stream) => Pin::new(stream).poll_read(context, buffer),
        }
    }
}

impl AsyncWrite for IpcStream {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<Result<usize, io::Error>> {
        match self.get_mut() {
            Self::Server(stream) => Pin::new(stream).poll_write(context, buffer),
            Self::Client(stream) => Pin::new(stream).poll_write(context, buffer),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Result<(), io::Error>> {
        match self.get_mut() {
            Self::Server(stream) => Pin::new(stream).poll_flush(context),
            Self::Client(stream) => Pin::new(stream).poll_flush(context),
        }
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Result<(), io::Error>> {
        match self.get_mut() {
            Self::Server(stream) => Pin::new(stream).poll_shutdown(context),
            Self::Client(stream) => Pin::new(stream).poll_shutdown(context),
        }
    }
}

/// Bound current-user Named Pipe and lifecycle-bound named mutex.
pub struct IpcListener {
    endpoint: String,
    next: NamedPipeServer,
    _instance: security::WindowsInstanceGuard,
}

impl IpcListener {
    /// Acquires the per-user mutex and creates the first secure pipe instance.
    pub fn bind(config: &IpcConfig) -> Result<Self, BindError> {
        DaemonInstance::acquire(config)?.bind()
    }

    /// Accepts one client and immediately provisions the next secure instance.
    pub async fn accept(&mut self) -> io::Result<IpcStream> {
        self.next.connect().await?;
        let mut options = ServerOptions::new();
        options.reject_remote_clients(true);
        let replacement = security::create_secure_pipe(&options, &self.endpoint)?;
        let connected = std::mem::replace(&mut self.next, replacement);
        Ok(IpcStream::Server(connected))
    }
}

/// Opens and verifies the current-user Named Pipe before sending any request.
pub async fn connect(config: &IpcConfig) -> io::Result<IpcStream> {
    let endpoint = endpoint_display(config)?;
    connect_current_user_endpoint(&endpoint)
        .await
        .map(IpcStream::Client)
}

async fn connect_current_user_endpoint(endpoint: &str) -> io::Result<NamedPipeClient> {
    let pipe = ClientOptions::new()
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(endpoint)?;
    let current_sid = security::current_user_sid_string()?;
    security::validate_current_user_only_dacl(pipe.as_raw_handle().cast(), &current_sid).map_err(
        |_| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "untrusted Windows IPC DACL",
            )
        },
    )?;
    local_ipc::verify_local_server_user(&pipe, &current_sid)?;
    Ok(pipe)
}

/// Returns the SID-qualified pipe name.
pub fn endpoint_display(config: &IpcConfig) -> io::Result<String> {
    let sid = ipc_scope(config)?;
    Ok(format!(r"\\.\pipe\vrclearn.ALCOMD.{sid}.rpc-v1"))
}

pub(crate) fn cleanup_guard() -> Result<impl Sized, BindError> {
    let sid = ipc_scope(&IpcConfig::default())?;
    security::acquire_instance_mutex(&format!(r"Local\vrclearn.ALCOMD.{sid}.cleanup"))
}

pub(crate) fn gui_config_base() -> io::Result<std::path::PathBuf> {
    known_folder::roaming_app_data_directory()
}

/// Returns the current user's formal Windows Local AppData known folder.
pub fn local_app_data_directory() -> io::Result<std::path::PathBuf> {
    known_folder::local_app_data_directory()
}

pub(crate) fn user_profile_directory() -> io::Result<std::path::PathBuf> {
    known_folder::user_profile_directory()
}

/// Creates the product data directory and returns its state database path.
pub fn state_database_path(config: &DataConfig) -> io::Result<std::path::PathBuf> {
    let directory = data_directory_path(config)?;
    if !directory.is_absolute()
        || directory.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "state data directory must be an absolute normalized path",
        ));
    }
    std::fs::create_dir_all(&directory)?;
    let metadata = std::fs::symlink_metadata(&directory)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "state data path is not a directory",
        ));
    }
    Ok(directory.join("state.db"))
}

pub(super) fn data_directory_path(config: &DataConfig) -> io::Result<std::path::PathBuf> {
    match config.data_directory() {
        Some(directory) => Ok(directory.to_path_buf()),
        None => Ok(local_app_data_directory()?
            .join(env!("ALCOMD_PRODUCT_DIRECTORY"))
            .join("data")),
    }
}

fn ipc_scope(config: &IpcConfig) -> io::Result<String> {
    // A test daemon must never share the developer's mutex or named pipe.
    #[cfg(feature = "isolated-test-ipc")]
    if let Some(token) = config.runtime_directory().and_then(|path| path.to_str())
        && token.len() == 32
        && token.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Ok(format!(
            "{}.test.{token}",
            security::current_user_sid_string()?
        ));
    }
    if config.runtime_directory().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "runtime-directory overrides are not supported on Windows",
        ));
    }
    security::current_user_sid_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn simultaneous_clients_can_claim_only_one_startup_attempt() {
        let first = CoreStartupGuard::try_acquire()
            .expect("claim Core startup")
            .expect("one active launch attempt");
        assert!(
            CoreStartupGuard::try_acquire()
                .expect("observe claim")
                .is_none()
        );
        drop(first);
        assert!(
            CoreStartupGuard::try_acquire()
                .expect("claim released launch")
                .is_some()
        );
    }

    #[tokio::test]
    async fn native_rpc_connect_checks_the_pipe_dacl_before_use() {
        let endpoint = format!(
            r"\\.\pipe\alcomd-test-rpc-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        assert_eq!(
            connect_current_user_endpoint(&endpoint)
                .await
                .expect_err("absent endpoint")
                .kind(),
            io::ErrorKind::NotFound
        );
        let mut options = ServerOptions::new();
        options
            .first_pipe_instance(true)
            .reject_remote_clients(true);
        let unchecked = options.create(&endpoint).expect("non-product DACL");
        assert_eq!(
            connect_current_user_endpoint(&endpoint)
                .await
                .expect_err("untrusted DACL")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        drop(unchecked);
        let secure =
            security::create_secure_pipe(&options, &endpoint).expect("private product DACL");
        let client = connect_current_user_endpoint(&endpoint)
            .await
            .expect("verified pipe");
        secure.connect().await.expect("same-account connection");
        drop((client, secure));
    }

    #[test]
    fn isolated_state_database_path_stays_inside_the_override() {
        let directory = std::env::temp_dir().join(format!(
            "alcomd-data-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos()
        ));
        let path = state_database_path(&DataConfig::isolated(directory.clone()))
            .expect("isolated state path");
        assert_eq!(path, directory.join("state.db"));
        std::fs::remove_dir(directory).expect("remove isolated data directory");
    }
}
