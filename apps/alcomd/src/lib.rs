//! Local MCP transports backed by Core's shared MCP business identity.

use std::{borrow::Cow, sync::Mutex, time::Duration};

use rmcp::{
    ErrorData, RoleServer, Service,
    model::{
        ClientNotification, ClientRequest, DiscoverResult, ErrorCode, Implementation,
        ProtocolVersion, ServerCapabilities, ServerConfig, ServerResult,
    },
    service::{NotificationContext, RequestContext, serve_directly},
};
use tokio::io::{AsyncRead, AsyncWrite};

mod http;
mod observations;
#[cfg(test)]
mod stdio_tests;
mod stdio_transport;
mod subscriptions;
mod tools;
pub use http::HttpServer;
pub use http::loopback_authorization;

/// Human-readable guidance shared by the CLI and MCP. Machine results keep the Core DTO.
pub fn product_update_guidance(state: &str) -> Option<&'static str> {
    Some(match state {
        "windowsInstaller" => {
            "Check for updates here. Windows Installer will upgrade the MSI in its current installation scope."
        }
        "microsoftStore" => "Open Microsoft Store to update this installation.",
        "debianPackage" => {
            "Check for updates here. After you confirm, the system will ask for administrator approval to install the verified DEB with APT."
        }
        "macosBundle" => "Open the app for Sparkle updates, or replace the app using a newer DMG.",
        _ => return None,
    })
}

/// The stateless discovery revision, with required per-request metadata.
pub const MCP_PROTOCOL_VERSION: ProtocolVersion = ProtocolVersion::V_2026_07_28;
const INITIALIZE_PROTOCOL_VERSION: ProtocolVersion = ProtocolVersion::V_2025_06_18;

/// Exercise bounded STDIO framing without Core in protocol unit tests.
#[cfg(test)]
async fn serve_stdio<R, W>(input: R, output: W) -> anyhow::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    serve_stdio_with_client(input, output, None, None, std::future::pending()).await?;
    Ok(())
}

/// Run MCP over the caller's streams with the local Core connection.
pub async fn serve_connected_stdio<R, W>(
    input: R,
    output: W,
    config: alcomd_client::ClientConfig,
) -> anyhow::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    serve_connected_stdio_until(input, output, config, std::future::pending()).await?;
    Ok(())
}

/// Runs STDIO until the streams close or the host requests a normal shutdown.
pub async fn serve_connected_stdio_until<R, W>(
    input: R,
    output: W,
    config: alcomd_client::ClientConfig,
    shutdown: impl Future<Output = ()> + Send,
) -> anyhow::Result<bool>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let config = core_configuration(config);
    let core = alcomd_client::AlcomdClient::connect(config.clone())
        .await
        .map_err(|error| match error.startup_diagnostic() {
            Some((code, message)) => anyhow::anyhow!("{code}: {message}"),
            None => anyhow::anyhow!("MCP Core connection is unavailable"),
        })?;
    serve_stdio_with_client(input, output, Some(core), Some(config), shutdown).await
}

fn core_connection_error(error: alcomd_client::ClientError) -> ErrorData {
    match error.startup_diagnostic() {
        Some((code, message)) => {
            ErrorData::internal_error(message, Some(serde_json::json!({"code":code})))
        }
        None => ErrorData::internal_error("Core connection is unavailable", None),
    }
}

fn core_configuration(config: alcomd_client::ClientConfig) -> alcomd_client::ClientConfig {
    config.with_client_name("").with_mcp_local()
}

async fn serve_stdio_with_client<R, W>(
    input: R,
    output: W,
    client: Option<alcomd_client::AlcomdClient>,
    configuration: Option<alcomd_client::ClientConfig>,
    shutdown: impl Future<Output = ()> + Send,
) -> anyhow::Result<bool>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let bound = client.is_some();
    let notifications = configuration.is_some()
        && client.as_ref().is_some_and(|core| {
            core.supports_capability(alcomd_protocol::CAPABILITY_MCP_TOOLS_NOTIFICATIONS_V1)
        });
    let observations = configuration.as_ref().map(|config| {
        observations::Tracker::start(alcomd_protocol::McpTransportKind::Stdio, config.clone())
    });
    let observed_connection = observations
        .and_then(|tracker| tracker.connection(alcomd_protocol::McpTransportConnectionStage::Idle))
        .map(std::sync::Arc::new);
    let transport = stdio_transport::StdioTransport::new(input, output);
    // Start the SDK dispatcher directly so it can serve either lifecycle. STDIO
    // keeps only the selected lifecycle for the duration of its own pipes.
    let service = serve_directly(
        ProtocolService {
            core: tokio::sync::Mutex::new(client),
            listed_catalog: Mutex::new(None),
            bound,
            events_config: configuration.clone(),
            configuration,
            notifications,
            subscription_limits: Default::default(),
            observed_connection,
            lifecycle: Lifecycle::Stdio(Mutex::new(StdioPhase::Pending)),
        },
        transport,
        None,
    );
    let cancel = service.cancellation_token();
    let waiting = service.waiting();
    tokio::pin!(waiting);
    tokio::select! {
        result = &mut waiting => {
            result?;
            Ok(false)
        }
        () = shutdown => {
            cancel.cancel();
            tokio::time::timeout(Duration::from_secs(3), waiting).await??;
            Ok(true)
        }
    }
}

enum Lifecycle {
    Stdio(Mutex<StdioPhase>),
    Http { initializes: bool },
}

enum StdioPhase {
    Pending,
    AwaitingInitialized(Option<String>),
    Initialized(Option<String>),
    Discover,
}

struct ProtocolService {
    core: tokio::sync::Mutex<Option<alcomd_client::AlcomdClient>>,
    listed_catalog: Mutex<Option<String>>,
    events_config: Option<alcomd_client::ClientConfig>,
    bound: bool,
    configuration: Option<alcomd_client::ClientConfig>,
    notifications: bool,
    subscription_limits: subscriptions::Limits,
    observed_connection: Option<std::sync::Arc<observations::Connection>>,
    lifecycle: Lifecycle,
}

impl ProtocolService {
    async fn core_client(
        &self,
    ) -> Result<tokio::sync::MutexGuard<'_, Option<alcomd_client::AlcomdClient>>, ErrorData> {
        let mut guard = self.core.lock().await;
        if let Some(config) = &self.configuration
            && guard.as_ref().is_none_or(|client| !client.is_usable())
        {
            *guard = Some(
                alcomd_client::AlcomdClient::connect(config.clone())
                    .await
                    .map_err(core_connection_error)?,
            );
        }
        Ok(guard)
    }

    async fn ensure_current(&self) -> Result<(), ErrorData> {
        if let Some(core) = self.core_client().await?.as_mut() {
            core.system_status().await.map_err(core_connection_error)?;
        }
        Ok(())
    }

    fn uses_initialize_lifecycle(&self) -> Result<bool, ErrorData> {
        match &self.lifecycle {
            Lifecycle::Http { initializes } => Ok(*initializes),
            Lifecycle::Stdio(phase) => match &*phase.lock().map_err(|_| lifecycle_unavailable())? {
                StdioPhase::Pending | StdioPhase::Discover => Ok(false),
                StdioPhase::AwaitingInitialized(_) => Err(ErrorData::invalid_request(
                    "Expected notifications/initialized",
                    None,
                )),
                StdioPhase::Initialized(_) => Ok(true),
            },
        }
    }

    fn stdio_client_name(
        &self,
        context: &RequestContext<RoleServer>,
    ) -> Result<Option<String>, ErrorData> {
        let Lifecycle::Stdio(phase) = &self.lifecycle else {
            return Ok(None);
        };
        let phase = phase.lock().map_err(|_| lifecycle_unavailable())?;
        if let StdioPhase::Initialized(name) = &*phase {
            return Ok(name.clone());
        }
        Ok(context
            .meta
            .client_info()
            .and_then(|info| reported_client_name(&info.name)))
    }

    async fn declare_stdio_client(&self, name: Option<&str>) {
        if let (Some(config), Some(name)) = (&self.configuration, name) {
            // The declaration has no business call and never prevents MCP initialization.
            let _ = tokio::time::timeout(
                Duration::from_millis(750),
                alcomd_client::AlcomdClient::connect(config.clone().with_client_name(name)),
            )
            .await;
        }
    }
}

fn reported_client_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

impl Service<RoleServer> for ProtocolService {
    async fn handle_request(
        &self,
        request: ClientRequest,
        context: RequestContext<RoleServer>,
    ) -> Result<ServerResult, ErrorData> {
        if let ClientRequest::InitializeRequest(request) = request {
            let Lifecycle::Stdio(phase) = &self.lifecycle else {
                return Err(unsupported_method());
            };
            let params = request.params;
            let client_name = reported_client_name(&params.client_info.name);
            let result = {
                let mut phase = phase.lock().map_err(|_| lifecycle_unavailable())?;
                if !matches!(*phase, StdioPhase::Pending) {
                    return Err(ErrorData::invalid_request(
                        "MCP lifecycle already selected",
                        None,
                    ));
                }
                let result = initialize_info(&params.protocol_version, self.bound)?;
                *phase = StdioPhase::AwaitingInitialized(client_name.clone());
                result
            };
            if let Some(connection) = &self.observed_connection {
                connection.client_name(Some(params.client_info.name));
            }
            self.declare_stdio_client(client_name.as_deref()).await;
            return Ok(ServerResult::InitializeResult(result));
        }
        let initializes = self.uses_initialize_lifecycle()?;
        if initializes {
            if let Some(version) = context.meta.protocol_version()
                && version != INITIALIZE_PROTOCOL_VERSION
            {
                return Err(ErrorData::unsupported_protocol_version(
                    version,
                    &[INITIALIZE_PROTOCOL_VERSION],
                ));
            }
            match request {
                ClientRequest::PingRequest(_) => return Ok(ServerResult::empty(())),
                ClientRequest::ListToolsRequest(_) | ClientRequest::CallToolRequest(_) => {}
                _ => return Err(unsupported_method()),
            }
        } else {
            validate_discovery_metadata(&context)?;
            if let Lifecycle::Stdio(phase) = &self.lifecycle {
                let mut phase = phase.lock().map_err(|_| lifecycle_unavailable())?;
                match *phase {
                    StdioPhase::Pending | StdioPhase::Discover => *phase = StdioPhase::Discover,
                    _ => {
                        return Err(ErrorData::invalid_request(
                            "MCP lifecycle already selected",
                            None,
                        ));
                    }
                }
            }
        }
        let observed_method = match &request {
            ClientRequest::DiscoverRequest(_) => {
                Some(alcomd_protocol::McpTransportMethod::Discover)
            }
            ClientRequest::ListToolsRequest(_) => {
                Some(alcomd_protocol::McpTransportMethod::ListTools)
            }
            ClientRequest::CallToolRequest(_) => {
                Some(alcomd_protocol::McpTransportMethod::CallTool)
            }
            ClientRequest::SubscriptionsListenRequest(_) => {
                Some(alcomd_protocol::McpTransportMethod::Listen)
            }
            _ => None,
        };
        let observed_request = self
            .observed_connection
            .as_ref()
            .and_then(|connection| {
                connection.client_name(context.meta.client_info().map(|info| info.name));
                observed_method.and_then(|method| connection.request(method))
            })
            .map(std::sync::Arc::new);
        if let ClientRequest::SubscriptionsListenRequest(request) = request {
            if !self.notifications {
                return Err(unsupported_method());
            }
            if subscriptions::accepted(&request.params.notifications).is_none() {
                return Err(ErrorData::invalid_params(
                    "No supported notification filter was requested",
                    None,
                ));
            }
            let permit = self.subscription_limits.acquire()?;
            let mut config = self.configuration.clone().ok_or_else(unsupported_method)?;
            if let Some(name) = self.stdio_client_name(&context)? {
                config = config.with_client_name(&name);
            }
            let prepared = tokio::select! {
                biased;
                () = context.ct.cancelled() => return Err(ErrorData::internal_error("MCP request cancelled",None)),
                result = subscriptions::Prepared::connect(config, permit) => result?,
            };
            return Service::handle_request(
                &subscriptions::StdioHandler(prepared, observed_request),
                ClientRequest::SubscriptionsListenRequest(request),
                context,
            )
            .await;
        }
        if let ClientRequest::CallToolRequest(request) = request {
            if !self.bound {
                return Err(unsupported_method());
            }
            let stdio_name = self.stdio_client_name(&context)?;
            // SDK cancellation signals the context; it does not drop this
            // handler automatically. Drop only the protocol exchange. The
            // typed client quarantines an interrupted IPC stream, while Core
            // retains and executes any Operation it has already accepted.
            let invoke = async {
                let mut guard = self.core_client().await?;
                let Some(core) = guard.as_mut() else {
                    return Ok(ServerResult::CallToolResult(tools::interrupted(false)));
                };
                // A discovery stream can carry different names on consecutive requests.
                // Use an independent IPC handshake for this call's metadata. If a second
                // connection cannot be opened, the unnamed control connection still works.
                let mut named_core = None;
                if let (Some(config), Some(name)) = (&self.configuration, stdio_name.as_deref()) {
                    named_core =
                        alcomd_client::AlcomdClient::connect(config.clone().with_client_name(name))
                            .await
                            .ok();
                }
                let core = named_core.as_mut().unwrap_or(core);
                let listed = self
                    .listed_catalog
                    .lock()
                    .map_err(|_| lifecycle_unavailable())?
                    .clone();
                tools::execute(core, request.params, self.events_config.as_ref(), listed)
                    .await
                    .map(ServerResult::CallToolResult)
            };
            let outcome = tokio::select! {
                biased;
                () = context.ct.cancelled() => None,
                result = invoke => Some(result),
            };
            return match outcome {
                Some(result) => result,
                None => {
                    self.core.lock().await.take();
                    Err(ErrorData::internal_error("MCP request cancelled", None))
                }
            };
        }
        // Discovery checks that its bound Core connection is still current.
        self.ensure_current().await?;
        if !initializes
            && matches!(
                &request,
                ClientRequest::DiscoverRequest(_) | ClientRequest::ListToolsRequest(_)
            )
        {
            self.declare_stdio_client(self.stdio_client_name(&context)?.as_deref())
                .await;
        }
        match request {
            ClientRequest::DiscoverRequest(_) => Ok(ServerResult::DiscoverResult(
                DiscoverResult::from_server_info(vec![MCP_PROTOCOL_VERSION], self.get_info()),
            )),
            ClientRequest::ListToolsRequest(request) if self.bound => {
                let cursor = request.params.and_then(|p| p.cursor);
                let mut guard = self.core_client().await?;
                let core = guard.as_mut().ok_or_else(unsupported_method)?;
                let (page, fingerprint) = tools::list(core, cursor).await?;
                *self
                    .listed_catalog
                    .lock()
                    .map_err(|_| lifecycle_unavailable())? = Some(fingerprint);
                Ok(ServerResult::ListToolsResult(page))
            }
            // A protocol-only test transport does not advertise business tools.
            _ => Err(unsupported_method()),
        }
    }

    async fn handle_notification(
        &self,
        notification: ClientNotification,
        _context: NotificationContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        if matches!(notification, ClientNotification::InitializedNotification(_))
            && let Lifecycle::Stdio(phase) = &self.lifecycle
        {
            let mut phase = phase.lock().map_err(|_| lifecycle_unavailable())?;
            if let StdioPhase::AwaitingInitialized(name) = &mut *phase {
                *phase = StdioPhase::Initialized(name.take());
            }
        }
        // SDK request cancellation never cancels an accepted Core operation.
        Ok(())
    }

    fn get_info(&self) -> ServerConfig {
        server_info(self.bound, self.notifications)
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Owned(vec![MCP_PROTOCOL_VERSION])
    }
}

fn validate_discovery_metadata(context: &RequestContext<RoleServer>) -> Result<(), ErrorData> {
    let missing = context.meta.missing_required_keys(&MCP_PROTOCOL_VERSION);
    if !missing.is_empty() {
        return Err(ErrorData::invalid_params(
            format!(
                "Missing or malformed request metadata: {}",
                missing.join(", ")
            ),
            None,
        ));
    }
    let requested = context
        .meta
        .protocol_version()
        .ok_or_else(|| ErrorData::invalid_params("Missing request protocol version", None))?;
    if requested != MCP_PROTOCOL_VERSION {
        return Err(ErrorData::unsupported_protocol_version(
            requested,
            &[MCP_PROTOCOL_VERSION],
        ));
    }
    Ok(())
}

fn lifecycle_unavailable() -> ErrorData {
    ErrorData::internal_error("MCP lifecycle unavailable", None)
}

fn initialize_info(requested: &ProtocolVersion, bound: bool) -> Result<ServerConfig, ErrorData> {
    if *requested != INITIALIZE_PROTOCOL_VERSION {
        return Err(ErrorData::unsupported_protocol_version(
            requested.clone(),
            &[INITIALIZE_PROTOCOL_VERSION],
        ));
    }
    Ok(server_info(bound, false).with_protocol_version(INITIALIZE_PROTOCOL_VERSION))
}

fn server_info(bound: bool, notifications: bool) -> ServerConfig {
    let capabilities = if bound && notifications {
        ServerCapabilities::builder()
            .enable_tools()
            .enable_tool_list_changed()
            .build()
    } else if bound {
        ServerCapabilities::builder().enable_tools().build()
    } else {
        ServerCapabilities::default()
    };
    ServerConfig::new(capabilities)
        .with_protocol_version(MCP_PROTOCOL_VERSION)
        .with_server_info(Implementation::new(
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION"),
        ))
}

fn unsupported_method() -> ErrorData {
    ErrorData::new(ErrorCode::METHOD_NOT_FOUND, "Method not supported", None)
}
