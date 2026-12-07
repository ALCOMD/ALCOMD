//! Shared errors for read-only extension and transport observations.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ManagementErrorCode {
    InvalidArgument,
    PermissionDenied,
    ScopeDenied,
    LeaseExpired,
    LeaseRevoked,
    RevisionConflict,
    IdempotencyConflict,
    ResourceLimit,
    Cancelled,
    Unavailable,
    WriteOutcomeUnknown,
    InternalError,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagementError {
    pub code: ManagementErrorCode,
    pub diagnostic_id: Option<String>,
}
impl From<ManagementErrorCode> for ManagementError {
    fn from(code: ManagementErrorCode) -> Self {
        Self {
            code,
            diagnostic_id: None,
        }
    }
}
