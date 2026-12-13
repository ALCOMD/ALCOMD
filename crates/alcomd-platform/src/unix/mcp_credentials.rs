//! Same-account local socket for a single, already bound loopback port.
use super::{
    IpcConfig, IpcStream, connect_named, ensure_private_runtime_directory, protected_socket_stat,
    remove_stale_socket, runtime_path, secure_socket_node, validate_socket_path_length,
};
use rustix::{
    fd::OwnedFd,
    fs::{AtFlags, unlinkat},
    process::geteuid,
};
use std::io;
use tokio::net::UnixListener;

fn name(port: u16) -> String {
    // Keep the socket name no longer than Core's own rpc-v1.sock on macOS.
    format!("mcp1-{port}")
}

pub struct Listener {
    socket: UnixListener,
    directory: OwnedFd,
    name: String,
    inode: u64,
}

/// Bind only after reserving the TCP port, which serializes recovery of stale nodes.
pub fn bind(port: u16) -> io::Result<Listener> {
    let name = name(port);
    let root = runtime_path(&IpcConfig::default())?;
    let path = root.join(&name);
    validate_socket_path_length(&path)?;
    let directory = ensure_private_runtime_directory(&root)?;
    remove_stale_socket(&directory, &name)?;
    let socket = UnixListener::bind(path)?;
    secure_socket_node(&directory, &name)?;
    let inode = protected_socket_stat(&directory, &name)?.st_ino;
    Ok(Listener {
        socket,
        directory,
        name,
        inode,
    })
}

impl Listener {
    pub async fn accept(&mut self) -> io::Result<IpcStream> {
        loop {
            let (stream, _) = self.socket.accept().await?;
            if stream
                .peer_cred()
                .is_ok_and(|peer| peer.uid() == geteuid().as_raw())
            {
                return Ok(stream);
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if protected_socket_stat(&self.directory, &self.name)
            .is_ok_and(|stat| stat.st_ino == self.inode)
        {
            let _ = unlinkat(&self.directory, self.name.as_str(), AtFlags::empty());
        }
    }
}

/// Verify the directory, socket permissions and peer UID on connection.
pub async fn connect(port: u16) -> io::Result<IpcStream> {
    connect_named(&IpcConfig::default(), &name(port)).await
}
