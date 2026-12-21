//! Private, bounded installation pipe. No paths or URLs cross this boundary.
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 4096;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    Install {
        format: crate::product_update::UpdateFormat,
        version: String,
        catalog_sha256: [u8; 32],
    },
    PollInstaller,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Ready(String),
    InstallerOpen,
    Restarting,
}
