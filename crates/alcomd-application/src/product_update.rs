//! Shared product update policy. The platform adapter owns the verified worker.
use crate::{AccessContext, ApplicationError, Permission};

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Status,
    Check,
    Download(String),
    Install { version: String, confirm: bool },
    Cancel,
}

#[derive(Debug, Copy, Clone)]
pub enum Phase<'a> {
    Idle,
    Checking,
    Available(&'a str),
    Downloading,
    Ready(&'a str),
    HandedOff,
}

impl Action {
    pub fn authorize(&self, access: &AccessContext) -> Result<(), ApplicationError> {
        access.require(Permission::SettingsRead)?;
        if !matches!(self, Self::Status) {
            access.require(Permission::SettingsManage)?;
        }
        Ok(())
    }

    /// Only the exact version shown to the caller can be downloaded or installed.
    #[must_use]
    pub fn allowed(&self, phase: Phase<'_>) -> bool {
        match (self, phase) {
            (Self::Status, _)
            | (Self::Check, Phase::Idle | Phase::Available(_) | Phase::Ready(_))
            | (Self::Cancel, Phase::Checking | Phase::Downloading) => true,
            (Self::Download(version), Phase::Available(current))
            | (
                Self::Install {
                    version,
                    confirm: true,
                },
                Phase::Ready(current),
            ) => !version.is_empty() && version == current,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_needs_confirmation_the_staged_version_and_manage_access() {
        let read = AccessContext::new(
            crate::PrincipalId::local_owner(),
            [Permission::SettingsRead],
        );
        let install = |confirm| Action::Install {
            version: "4.1.0".into(),
            confirm,
        };
        assert!(Action::Status.authorize(&read).is_ok());
        assert!(install(true).authorize(&read).is_err());
        assert!(install(true).authorize(&AccessContext::local_mcp()).is_ok());
        assert!(!install(false).allowed(Phase::Ready("4.1.0")));
        assert!(!install(true).allowed(Phase::Ready("4.1.1")));
        assert!(install(true).allowed(Phase::Ready("4.1.0")));
        assert!(!Action::Check.allowed(Phase::Checking));
        assert!(Action::Cancel.allowed(Phase::Downloading));
        assert!(!Action::Cancel.allowed(Phase::HandedOff));
        assert!(!Action::Download("4.2.0".into()).allowed(Phase::Available("4.1.0")));
    }
}
