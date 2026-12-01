use std::fs::{self, DirBuilder};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(crate) const ATTACHMENTS_LIMIT: u64 = 1024 * 1024 * 1024;

#[derive(Serialize)]
pub(crate) struct BundleFile {
    pub(crate) path: String,
    pub(crate) sha256: String,
    pub(crate) size: u64,
}

pub(crate) fn file_summary(root: &Path, name: &str) -> Result<BundleFile> {
    let (mut file, _) = alcomd_platform::open_plain_file(&root.join(name))?;
    let size = file.metadata()?.len();
    let mut bytes = [0; 65536];
    let mut sha = Sha256::new();
    loop {
        let read = file.read(&mut bytes)?;
        if read == 0 {
            break;
        }
        sha.update(&bytes[..read]);
    }
    Ok(BundleFile {
        path: name.into(),
        sha256: hex_digest(&sha.finalize()),
        size,
    })
}

pub(crate) struct Stage {
    pub(crate) path: PathBuf,
    identity: Vec<u8>,
    pub(crate) published: bool,
}

impl Stage {
    pub(crate) fn create(parent: &Path) -> Result<Self> {
        let path = parent.join(format!(".alcomd-migration-{}", Uuid::new_v4()));
        let builder = &mut DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path)?;
        let (path, identity) = alcomd_platform::resolve_plain_storage_directory(&path)?;
        Ok(Self {
            path,
            identity,
            published: false,
        })
    }

    pub(crate) fn current(&self) -> bool {
        alcomd_platform::resolve_plain_storage_directory(&self.path)
            .is_ok_and(|(_, identity)| identity == self.identity)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.published && self.current() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

pub(crate) fn hex_digest(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(encoded, "{byte:02x}").expect("writing to String");
    }
    encoded
}
