//! Source readers and merge steps used by Core's account import use case.
mod common;
mod litedb;
mod profile;
mod selection;
mod selection_templates;
mod templates;

use alcomd_protocol::{self as rpc, METHOD_OPERATIONS_GET, Operation, OperationsGetParams};
use common::{ATTACHMENTS_LIMIT, Stage, file_summary, hex_digest};
pub use selection::{apply, preview};
use serde_json::json;

#[derive(Debug)]
pub enum StepError {
    Remote(rpc::RpcError),
    InvalidResponse,
}
impl std::fmt::Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Remote(e) => f.write_str(&e.code),
            Self::InvalidResponse => f.write_str("invalid import step response"),
        }
    }
}
impl std::error::Error for StepError {}

/// The host runs each fixed step with the original account, permissions and log actor.
pub trait Target: Send + Sync {
    fn supports_capability(&self, name: &str) -> bool;
    fn staging_root(&self) -> &std::path::Path;
    fn execute(
        &self,
        method: &'static str,
        params: serde_json::Value,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<serde_json::Value, StepError>> + Send + '_>,
    >;
}

struct Steps<'a>(&'a dyn Target);
impl Steps<'_> {
    fn supports_capability(&self, name: &str) -> bool {
        self.0.supports_capability(name)
    }
    async fn call<P: serde::Serialize, R: serde::de::DeserializeOwned>(
        &self,
        method: &'static str,
        params: P,
    ) -> Result<R, StepError> {
        let value = self
            .0
            .execute(
                method,
                serde_json::to_value(params).map_err(|_| StepError::InvalidResponse)?,
            )
            .await?;
        serde_json::from_value(value).map_err(|_| StepError::InvalidResponse)
    }
    async fn operation_get(&self, operation_id: String) -> Result<Operation, StepError> {
        self.call(
            METHOD_OPERATIONS_GET,
            OperationsGetParams {
                operation_id,
                include_progress_items: false,
            },
        )
        .await
    }
    async fn settings_get(&self) -> Result<rpc::SettingsGetResult, StepError> {
        self.call(rpc::METHOD_SETTINGS_GET, json!({})).await
    }
    async fn settings_update(
        &self,
        params: rpc::SettingsUpdateParams,
    ) -> Result<rpc::SettingsGetResult, StepError> {
        self.call(rpc::METHOD_SETTINGS_UPDATE, params).await
    }
    async fn user_packages_list(
        &self,
        params: rpc::UserPackagesListParams,
    ) -> Result<rpc::UserPackagesListResult, StepError> {
        self.call(rpc::METHOD_PACKAGES_USER_PACKAGES_LIST, params)
            .await
    }
    async fn user_package_register(
        &self,
        params: rpc::UserPackageRegisterParams,
    ) -> Result<rpc::UserPackageWriteResult, StepError> {
        self.call(rpc::METHOD_PACKAGES_USER_PACKAGES_REGISTER, params)
            .await
    }
    async fn unity_installation_register(
        &self,
        params: rpc::UnityInstallationRegisterParams,
    ) -> Result<rpc::UnityInstallationResult, StepError> {
        self.call(rpc::METHOD_UNITY_INSTALLATIONS_REGISTER, params)
            .await
    }
    async fn unity_project_launch_config_get(
        &self,
        project_id: String,
    ) -> Result<rpc::ProjectUnityLaunchConfigResult, StepError> {
        self.call(
            rpc::METHOD_UNITY_PROJECT_LAUNCH_CONFIG_GET,
            rpc::UnityProjectIdParams { project_id },
        )
        .await
    }
    async fn unity_project_launch_config_set(
        &self,
        params: rpc::ProjectUnityLaunchConfigSetParams,
    ) -> Result<rpc::ProjectUnityLaunchConfigMutationResult, StepError> {
        self.call(rpc::METHOD_UNITY_PROJECT_LAUNCH_CONFIG_SET, params)
            .await
    }
    async fn project_templates_list(
        &self,
        params: rpc::ProjectTemplatesListParams,
    ) -> Result<rpc::ProjectTemplatesListResult, StepError> {
        self.call(rpc::METHOD_PROJECT_TEMPLATES_LIST, params).await
    }
    async fn project_templates_save(
        &self,
        params: rpc::ProjectTemplatesSaveParams,
    ) -> Result<rpc::ProjectTemplatesSaveResult, StepError> {
        self.call(rpc::METHOD_PROJECT_TEMPLATES_SAVE, params).await
    }
    async fn project_register(
        &self,
        params: rpc::ProjectRegisterParams,
    ) -> Result<rpc::ProjectWriteResult, StepError> {
        self.call(rpc::METHOD_PROJECTS_REGISTER, params).await
    }
    async fn project_set_favorite(
        &self,
        params: rpc::ProjectSetFavoriteParams,
    ) -> Result<rpc::ProjectWriteResult, StepError> {
        self.call(rpc::METHOD_PROJECTS_SET_FAVORITE, params).await
    }
    async fn repository_inspect(
        &self,
        source: rpc::RepositorySource,
    ) -> Result<rpc::RepositoryInspectResult, StepError> {
        self.call(
            rpc::METHOD_REPOSITORIES_INSPECT,
            rpc::RepositoryInspectParams {
                source,
                credentials: None,
            },
        )
        .await
    }
    async fn repositories_list(
        &self,
        cursor: Option<rpc::RegistryCursor>,
        limit: Option<u32>,
    ) -> Result<rpc::RepositoriesListResult, StepError> {
        self.call(
            rpc::METHOD_REPOSITORIES_LIST,
            rpc::RegistryListParams { cursor, limit },
        )
        .await
    }
    async fn repository_register(
        &self,
        preview_id: String,
        idempotency_key: String,
    ) -> Result<rpc::RepositoryWriteResult, StepError> {
        self.call(
            rpc::METHOD_REPOSITORIES_REGISTER,
            rpc::RepositoryRegisterParams {
                preview_id,
                idempotency_key,
            },
        )
        .await
    }
}
#[cfg(all(test, windows))]
static SELECTION_IPC_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
struct FixtureTarget {
    client: tokio::sync::Mutex<alcomd_client::AlcomdClient>,
    root: std::path::PathBuf,
}
#[cfg(test)]
impl Target for FixtureTarget {
    fn supports_capability(&self, name: &str) -> bool {
        self.client
            .try_lock()
            .expect("sequential fixture")
            .supports_capability(name)
    }
    fn staging_root(&self) -> &std::path::Path {
        &self.root
    }
    fn execute(
        &self,
        method: &'static str,
        params: serde_json::Value,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<serde_json::Value, StepError>> + Send + '_>,
    > {
        Box::pin(async move {
            let mut client = self.client.lock().await;
            macro_rules! call {
                ($method:ident,$params:expr) => {
                    serde_json::to_value(client.$method($params).await.map_err(|e| match e {
                        alcomd_client::ClientError::Remote(e) => StepError::Remote(e),
                        _ => StepError::InvalidResponse,
                    })?)
                    .map_err(|_| StepError::InvalidResponse)
                };
            }
            match method {
                rpc::METHOD_PACKAGES_USER_PACKAGES_LIST => call!(
                    user_packages_list,
                    serde_json::from_value(params).expect("list")
                ),
                rpc::METHOD_PACKAGES_USER_PACKAGES_REGISTER => call!(
                    user_package_register,
                    serde_json::from_value(params).expect("register")
                ),
                rpc::METHOD_PROJECT_TEMPLATES_SAVE => call!(
                    project_templates_save,
                    serde_json::from_value(params).expect("save")
                ),
                rpc::METHOD_PROJECT_TEMPLATES_LIST => call!(
                    project_templates_list,
                    serde_json::from_value(params).expect("templates")
                ),
                rpc::METHOD_OPERATIONS_GET => call!(
                    operation_get,
                    params["operationId"]
                        .as_str()
                        .expect("operation")
                        .to_owned()
                ),
                _ => panic!("unexpected step {method}"),
            }
        })
    }
}
