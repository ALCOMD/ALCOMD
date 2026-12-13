//! Same-account local pipe for a single, already bound loopback port.
use super::{DaemonInstance, IpcStream, connect_current_user_endpoint, security};
use crate::BindError;
use std::{io, time::Duration};

pub use super::IpcListener as Listener;

fn endpoint(port: u16) -> io::Result<String> {
    let sid = security::current_user_sid_string()?;
    Ok(format!(
        r"\\.\pipe\{}.{sid}.mcp-v1.{port}",
        env!("ALCOMD_BUNDLE_ID")
    ))
}

/// Use Core's pipe ACL and remote-client rejection, with a distinct name and lock.
pub fn bind(port: u16) -> io::Result<Listener> {
    let endpoint = endpoint(port)?;
    let mutex = format!(r"Local\{}", endpoint.trim_start_matches(r"\\.\pipe\"));
    let instance = security::acquire_instance_mutex(&mutex).map_err(|error| match error {
        BindError::AlreadyRunning => io::Error::from(io::ErrorKind::AddrInUse),
        BindError::Io(error) => error,
    })?;
    DaemonInstance { endpoint, instance }
        .bind()
        .map_err(io::Error::other)
}

/// Recheck pipe ACL and server SID before accepting any bytes.
pub async fn connect(port: u16) -> io::Result<IpcStream> {
    let endpoint = endpoint(port)?;
    loop {
        match connect_current_user_endpoint(&endpoint).await {
            Err(error)
                if error.raw_os_error()
                    == Some(windows_sys::Win32::Foundation::ERROR_PIPE_BUSY as i32) =>
            {
                // The next instance is provisioned immediately after accept.
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            result => return result.map(IpcStream::Client),
        }
    }
}
