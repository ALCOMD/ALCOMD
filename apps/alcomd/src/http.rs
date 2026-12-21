//! Loopback-only Streamable HTTP and HTTPS for the local MCP service.
use super::{INITIALIZE_PROTOCOL_VERSION, Lifecycle, MCP_PROTOCOL_VERSION, ProtocolService, tools};
use super::{observations, subscriptions};
use alcomd_client::{AlcomdClient, ClientConfig};
use http_body_util::{BodyExt, Full, Limited, combinators::BoxBody};
use hyper::{
    Request as HttpRequest, Response, StatusCode,
    body::{Body, Bytes, Frame, Incoming, SizeHint},
    header,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, Service,
    model::*,
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    convert::Infallible,
    future::Future,
    io,
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{Mutex, OwnedSemaphorePermit, Semaphore, watch},
    time::{Instant, Sleep},
};

const BODY_LIMIT: usize = 4 * 1024 * 1024;
const HEAD_LIMIT: usize = 16 * 1024;
const HEAD_COUNT: usize = 32;
const HEADER_TIME: Duration = Duration::from_secs(10);
const BODY_TIME: Duration = Duration::from_secs(15);
const CORE_TIME: Duration = Duration::from_secs(60);
const OUTPUT_TIME: Duration = Duration::from_secs(10);
const SUBSCRIPTION_FINAL_FRAME_RESERVE: Duration = Duration::from_secs(1);
type Sdk = StreamableHttpService<HttpHandler, NeverSessionManager>;
mod credentials;
pub use credentials::loopback_authorization;
mod tls;
mod write_bound;

pub struct HttpServer {
    listener: TcpListener,
    credentials: credentials::Channel,
    config: ClientConfig,
    tls: Option<Arc<rustls::ServerConfig>>,
}
impl HttpServer {
    /// The address is deliberately not a parameter: non-loopback is unsupported.
    pub async fn bind(port: u16, config: ClientConfig) -> io::Result<Self> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        Ok(Self {
            credentials: credentials::Channel::bind(listener.local_addr()?.port())?,
            listener,
            config,
            tls: None,
        })
    }
    /// Explicit TLS profile; never changes certificate trust or falls back to HTTP.
    pub async fn bind_https(
        port: u16,
        config: ClientConfig,
        cert: std::path::PathBuf,
        key: std::path::PathBuf,
    ) -> io::Result<Self> {
        let tls = tls::server_config(&cert, &key)?;
        let mut server = Self::bind(port, config).await?;
        server.tls = Some(Arc::new(tls));
        Ok(server)
    }
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
    pub async fn run_until(self, shutdown: impl Future<Output = ()> + Send) -> io::Result<()> {
        let authority = if self.tls.is_some() {
            format!("localhost:{}", self.local_addr()?.port())
        } else {
            self.local_addr()?.to_string()
        };
        let tls = self.tls.clone();
        let https = tls.is_some();
        let mut allowed_hosts = vec![authority.clone()];
        if https && authority == "localhost:443" {
            allowed_hosts.push("localhost".into());
        }
        let config = StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_stateless_protocol_metadata_required(true)
            .with_allowed_hosts(allowed_hosts)
            .enforce_origin_validation()
            .with_json_response(false)
            .with_sse_retry(None);
        let mut config = config;
        config.max_request_body_bytes = BODY_LIMIT;
        let sdk_shutdown = config.cancellation_token.clone();
        let observations = observations::Tracker::start(
            if self.tls.is_some() {
                alcomd_protocol::McpTransportKind::Https
            } else {
                alcomd_protocol::McpTransportKind::Http
            },
            self.config.clone(),
        );
        let state = Arc::new(State {
            observations,
            token: self.credentials.token.clone(),
            authority,
            config: self.config,
            requests: Arc::new(Semaphore::new(16)),
            http_config: config,
            https,
            subscription_limits: Default::default(),
        });
        let connections = Arc::new(Semaphore::new(32));
        let (stop, _) = watch::channel(false);
        let mut tasks = tokio::task::JoinSet::new();
        tokio::pin!(shutdown);
        let mut credentials = Box::pin(self.credentials.serve());
        loop {
            tokio::select! {
                biased;
                () = &mut shutdown => break,
                result = &mut credentials => return result,
                accepted = self.listener.accept() => {
                    let (stream, _) = accepted?;
                    let Ok(permit) = connections.clone().try_acquire_owned() else { drop(stream); continue; };
                    let state = Arc::clone(&state);
                    let tls=tls.clone();
                    let observed = state.observations.connection(alcomd_protocol::McpTransportConnectionStage::Accepted).map(Arc::new);
                    let mut stopping = stop.subscribe();
                    tasks.spawn(async move {
                        let _connection_permit = permit;
                        if let Some(tls)=tls {
                            if let Some(c)=&observed {c.stage(alcomd_protocol::McpTransportConnectionStage::Tls);}
                            let accepted=tokio::select! {
                                result=tokio::time::timeout(HEADER_TIME,tokio_rustls::TlsAcceptor::from(tls).accept(stream))=>result,
                                _=stopping.changed()=>return,
                            };
                            if let Ok(Ok(stream))=accepted { serve_stream(stream,state,stopping,observed).await }
                        } else { serve_stream(stream,state,stopping,observed).await }
                    });
                }
                _ = tasks.join_next(), if !tasks.is_empty() => {},
            }
        }
        state.token.revoke();
        drop(credentials);
        drop(self.listener);
        let _ = stop.send(true);
        sdk_shutdown.cancel();
        if tokio::time::timeout(Duration::from_secs(5), async {
            while tasks.join_next().await.is_some() {}
        })
        .await
        .is_err()
        {
            tasks.shutdown().await;
        }
        Ok(())
    }
}

async fn serve_stream<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static>(
    stream: S,
    state: Arc<State>,
    mut stopping: watch::Receiver<bool>,
    observed: Option<Arc<observations::Connection>>,
) {
    if let Some(c) = &observed {
        c.stage(alcomd_protocol::McpTransportConnectionStage::Idle);
    }
    let handler = service_fn(move |request| {
        let observed = observed.clone();
        let state = Arc::clone(&state);
        Box::pin(async move { Ok::<_, Infallible>(state.handle(request, observed).await) })
    });
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .max_headers(HEAD_COUNT)
        .max_buf_size(HEAD_LIMIT)
        .header_read_timeout(HEADER_TIME)
        .timer(TokioTimer::new());
    let stream = write_bound::WriteBound::new(stream, OUTPUT_TIME);
    let mut connection = builder.serve_connection(TokioIo::new(stream), handler);
    let completed = tokio::select! { result=std::future::poll_fn(|cx|connection.poll_without_shutdown(cx))=>Some(result),_=stopping.changed()=>None };
    if let Some(completed) = completed {
        let mut stream = connection.into_parts().io.into_inner();
        finish_stream(
            &mut stream,
            completed.is_err_and(|error| error.is_timeout()),
        )
        .await;
    }
}
async fn finish_stream<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    stream: &mut S,
    header_timed_out: bool,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    if header_timed_out {
        let _ = tokio::time::timeout(OUTPUT_TIME,stream.write_all(b"HTTP/1.1 408 Request Timeout\r\nContent-Length: 0\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n")).await;
    }
    if !matches!(
        tokio::time::timeout(OUTPUT_TIME, stream.shutdown()).await,
        Ok(Ok(()))
    ) {
        return;
    }
    // Closing with rejected input still in the receive queue can reset the
    // peer after our error response. Keep the read half open until its FIN,
    // discarding only bounded bytes/time; never parse another request here.
    let mut input = stream.take((BODY_LIMIT + HEAD_LIMIT) as u64);
    let _ = tokio::time::timeout(
        HEADER_TIME,
        tokio::io::copy(&mut input, &mut tokio::io::sink()),
    )
    .await;
}

struct State {
    observations: observations::Tracker,
    token: Arc<credentials::Token>,
    authority: String,
    config: ClientConfig,
    requests: Arc<Semaphore>,
    http_config: StreamableHttpServerConfig,
    https: bool,
    subscription_limits: subscriptions::Limits,
}
#[derive(Clone)]
struct BoundRequest {
    service: Arc<ProtocolService>,
    call_writes: Result<Option<bool>, ErrorData>,
    deadline: Instant,
    notifications: bool,
    initializes: bool,
    subscription: Arc<Mutex<Option<(subscriptions::Prepared, Instant)>>>,
    observed_request: Option<Arc<observations::Request>>,
    observed_connection: Option<Arc<observations::Connection>>,
}

impl State {
    async fn handle(
        &self,
        request: HttpRequest<Incoming>,
        observed: Option<Arc<observations::Connection>>,
    ) -> Response<GuardedBody> {
        let (mut parts, body) = request.into_parts();
        if parts.version != hyper::Version::HTTP_11 {
            return rejected(StatusCode::BAD_REQUEST);
        }
        let headers = &parts.headers;
        let host = match unique(headers, header::HOST.as_str()) {
            Ok(Some(value)) => value,
            _ => return rejected(StatusCode::BAD_REQUEST),
        };
        if let Some(authority) = parts.uri.authority()
            && (authority.as_str() != host
                || parts.uri.scheme_str() != Some(if self.https { "https" } else { "http" }))
        {
            return rejected(StatusCode::BAD_REQUEST);
        }
        if host != self.authority
            && !(self.https && self.authority == "localhost:443" && host == "localhost")
        {
            return rejected(StatusCode::FORBIDDEN);
        }
        if headers
            .keys()
            .any(|key| key.as_str() == "forwarded" || key.as_str().starts_with("x-forwarded-"))
        {
            return rejected(StatusCode::BAD_REQUEST);
        }
        if headers.contains_key(header::ORIGIN) {
            return rejected(StatusCode::FORBIDDEN);
        }
        if parts.uri.path() != "/mcp" {
            return rejected(StatusCode::NOT_FOUND);
        }
        if parts.uri.query().is_some()
            || headers.contains_key("mcp-session-id")
            || headers.contains_key("last-event-id")
        {
            return rejected(StatusCode::BAD_REQUEST);
        }
        if parts.method != hyper::Method::POST {
            let mut response = rejected(StatusCode::METHOD_NOT_ALLOWED);
            response
                .headers_mut()
                .insert(header::ALLOW, header::HeaderValue::from_static("POST"));
            return response;
        }
        if !self.token.accepts(headers) {
            let mut response = rejected(StatusCode::UNAUTHORIZED);
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("Bearer"),
            );
            return response;
        }
        // Unlike the SDK's Mcp-Method/Name helper, its protocol-version
        // lookup reads a single value. Reject ambiguous versions up front.
        let Ok(protocol_header) = unique(headers, "mcp-protocol-version") else {
            return rejected(StatusCode::BAD_REQUEST);
        };
        let initialize_version = INITIALIZE_PROTOCOL_VERSION.as_str();
        let initialize_header = protocol_header == Some(initialize_version);
        let has_protocol_header = protocol_header.is_some();
        if !json_content_type(headers) {
            return rejected(StatusCode::UNSUPPORTED_MEDIA_TYPE);
        }
        if let Ok(Some(encoding)) = unique(headers, header::CONTENT_ENCODING.as_str()) {
            if !encoding.eq_ignore_ascii_case("identity") {
                return rejected(StatusCode::UNSUPPORTED_MEDIA_TYPE);
            }
        } else if headers.contains_key(header::CONTENT_ENCODING) {
            return rejected(StatusCode::UNSUPPORTED_MEDIA_TYPE);
        }
        if !accepts_both(headers) {
            return rejected(StatusCode::NOT_ACCEPTABLE);
        }
        if body.size_hint().lower() > BODY_LIMIT as u64 {
            return rejected(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let Ok(permit) = self.requests.clone().try_acquire_owned() else {
            return rejected(StatusCode::TOO_MANY_REQUESTS);
        };
        let is_listen_hint =
            unique(headers, "mcp-method").ok().flatten() == Some("subscriptions/listen");
        let deadline = Instant::now()
            + if is_listen_hint {
                subscriptions::ESTABLISH_TIME
            } else {
                CORE_TIME
            };
        // The local credential and unrelated headers never enter SDK context or tracing.
        parts.headers.remove(header::AUTHORIZATION);
        parts.headers.remove(header::COOKIE);
        parts.headers.remove("baggage");
        let bytes =
            match tokio::time::timeout(BODY_TIME, Limited::new(body, BODY_LIMIT).collect()).await {
                Err(_) => return rejected(StatusCode::REQUEST_TIMEOUT),
                Ok(Err(e)) if e.is::<http_body_util::LengthLimitError>() => {
                    return rejected(StatusCode::PAYLOAD_TOO_LARGE);
                }
                Ok(Err(_)) => return rejected(StatusCode::BAD_REQUEST),
                Ok(Ok(data)) => data.to_bytes(),
            };
        // Admission policy only. Parsing/version/header/body agreement remain SDK-owned.
        let value: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return protocol_rejected(StatusCode::BAD_REQUEST, Value::Null, -32700),
        };
        let Some(method) = value["method"].as_str() else {
            return protocol_rejected(StatusCode::BAD_REQUEST, Value::Null, -32600);
        };
        if initialize_header && method == "notifications/initialized" && value.get("id").is_none() {
            if !matches!(serde_json::from_slice::<ClientJsonRpcMessage>(&bytes),
                Ok(ClientJsonRpcMessage::Notification(notification))
                    if matches!(notification.notification, ClientNotification::InitializedNotification(_)))
            {
                return rejected(StatusCode::BAD_REQUEST);
            }
            let mut response = Response::new(GuardedBody::new(
                Full::new(Bytes::new()).boxed(),
                None,
                None,
            ));
            *response.status_mut() = StatusCode::ACCEPTED;
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("no-store"),
            );
            return response;
        }
        if value.get("id").is_none() {
            return protocol_rejected(StatusCode::BAD_REQUEST, Value::Null, -32600);
        }
        let id = value["id"].clone();
        let initializes = if method == "initialize" {
            let Some(requested) = value["params"]["protocolVersion"].as_str() else {
                return protocol_rejected(StatusCode::BAD_REQUEST, id, -32602);
            };
            if requested != initialize_version {
                return protocol_rejected(StatusCode::BAD_REQUEST, id, -32022);
            }
            if has_protocol_header && !initialize_header {
                return protocol_rejected(StatusCode::BAD_REQUEST, id, -32020);
            }
            true
        } else {
            initialize_header
        };
        let allowed = if initializes {
            matches!(method, "initialize" | "ping" | "tools/list" | "tools/call")
        } else {
            matches!(
                method,
                "server/discover" | "tools/list" | "tools/call" | "subscriptions/listen"
            )
        };
        if !allowed {
            return protocol_rejected(StatusCode::NOT_FOUND, id, -32601);
        }
        // Classic requests select their version in the HTTP header. An inline
        // version marker belongs to the discovery lifecycle.
        if initializes
            && method != "initialize"
            && value["params"]["_meta"]
                .get("io.modelcontextprotocol/protocolVersion")
                .is_some()
        {
            return protocol_rejected(StatusCode::BAD_REQUEST, id, -32020);
        }
        let mut config = super::core_configuration(self.config.clone());
        // This Core connection serves only this HTTP request. Never reuse an
        // earlier initialize name on a stateless transport or a shared TCP link.
        let client_name = if method == "initialize" {
            InitializeRequestParams::deserialize(&value["params"])
                .ok()
                .and_then(|params| super::reported_client_name(&params.client_info.name))
        } else {
            RequestMetaObject::deserialize(&value["params"]["_meta"])
                .ok()
                .and_then(|meta| meta.client_info())
                .and_then(|info| super::reported_client_name(&info.name))
        };
        if let Some(name) = client_name {
            config = config.with_client_name(&name);
        }
        let mut core =
            match tokio::time::timeout_at(deadline, AlcomdClient::connect(config.clone())).await {
                Ok(Ok(core)) => core,
                Ok(Err(error)) => return core_unavailable(&error),
                Err(_) => return rejected(StatusCode::SERVICE_UNAVAILABLE),
            };
        let observed_request = observed
            .as_ref()
            .and_then(|c| observations::method(method).and_then(|m| c.request(m)))
            .map(Arc::new);
        let notifications =
            core.supports_capability(alcomd_protocol::CAPABILITY_MCP_TOOLS_NOTIFICATIONS_V1);
        let is_listen = method == "subscriptions/listen";
        // Resolve tool metadata after reading the body but before the SDK can
        // send SSE headers.
        let call_writes = match (method, value["params"]["name"].as_str()) {
            ("tools/call", Some(name))
                if tools::keyed_extension(name, value["params"]["arguments"].as_object()) =>
            {
                // The live catalogue may no longer include a recoverable call.
                Ok(Some(true))
            }
            ("tools/call", Some(name)) => {
                match tokio::time::timeout_at(deadline, tools::descriptor(&mut core, name)).await {
                    Ok(Ok(tool)) => Ok(tool.as_ref().map(tools::descriptor_writes)),
                    Ok(Err(_)) => Err(ErrorData::internal_error(
                        "The current tool catalogue is unavailable.",
                        None,
                    )),
                    Err(_) => Err(ErrorData::internal_error("Core catalogue timed out", None)),
                }
            }
            _ => Ok(None),
        };
        let (core, subscription) =
            if is_listen {
                if !is_listen_hint {
                    return protocol_rejected(StatusCode::BAD_REQUEST, id, -32020);
                }
                if !notifications {
                    return protocol_rejected(StatusCode::NOT_FOUND, id, -32601);
                }
                let requested: SubscriptionFilter =
                    match serde_json::from_value(value["params"]["notifications"].clone()) {
                        Ok(value) => value,
                        Err(_) => return protocol_rejected(StatusCode::BAD_REQUEST, id, -32602),
                    };
                if subscriptions::accepted(&requested).is_none() {
                    return protocol_rejected(StatusCode::BAD_REQUEST, id, -32602);
                }
                let permit = match self.subscription_limits.acquire() {
                    Ok(permit) => permit,
                    Err(_) => return rejected(StatusCode::TOO_MANY_REQUESTS),
                };
                let initial =
                    match tokio::time::timeout_at(deadline, subscriptions::fingerprint(&mut core))
                        .await
                    {
                        Ok(Ok(value)) => value,
                        Ok(Err(error)) => return core_unavailable(&error),
                        Err(_) => return rejected(StatusCode::SERVICE_UNAVAILABLE),
                    };
                (
                    None,
                    Some(subscriptions::Prepared::new(core, initial, permit)),
                )
            } else {
                (Some(core), None)
            };
        let service = Arc::new(ProtocolService {
            core: Mutex::new(core),
            // HTTP has no persistent MCP session. A client can return the
            // catalog_fingerprint advertised by its own tools/list response.
            listed_catalog: Default::default(),
            bound: true,
            events_config: Some(config),
            configuration: None,
            observed_connection: None,
            notifications,
            subscription_limits: Default::default(),
            lifecycle: Lifecycle::Http { initializes },
        });
        let subscription_deadline = subscription
            .as_ref()
            .map(|_| Instant::now() + subscriptions::MAX_AGE);
        let binding = BoundRequest {
            service: Arc::clone(&service),
            call_writes,
            deadline,
            notifications,
            initializes,
            subscription: Arc::new(Mutex::new(subscription.zip(subscription_deadline))),
            observed_request: observed_request.clone(),
            observed_connection: observed,
        };
        let request = HttpRequest::from_parts(parts, Full::new(bytes));
        let sdk_config = if initializes {
            self.http_config
                .clone()
                .with_stateless_protocol_metadata_required(false)
                .with_json_response(true)
        } else {
            self.http_config.clone()
        };
        let sdk: Sdk = StreamableHttpService::new(
            move || {
                Ok(HttpHandler {
                    binding: binding.clone(),
                })
            },
            Arc::new(NeverSessionManager::default()),
            sdk_config,
        );
        let response = if is_listen {
            match tokio::time::timeout_at(deadline, sdk.handle(request)).await {
                Ok(response) => response,
                Err(_) => return rejected(StatusCode::SERVICE_UNAVAILABLE),
            }
        } else {
            sdk.handle(request).await
        };
        let (mut parts, body) = response.into_parts();
        parts.headers.insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-store"),
        );
        if parts.status != StatusCode::OK {
            let status = parts.status;
            let data =
                tokio::time::timeout(OUTPUT_TIME, Limited::new(body, BODY_LIMIT).collect()).await;
            let code = data
                .ok()
                .and_then(Result::ok)
                .and_then(|b| serde_json::from_slice::<Value>(&b.to_bytes()).ok())
                .and_then(|v| v["error"]["code"].as_i64())
                .filter(|v| {
                    [
                        -32700, -32600, -32601, -32602, -32603, -32020, -32021, -32022,
                    ]
                    .contains(v)
                })
                .unwrap_or(-32603);
            return protocol_rejected(status, id, code);
        }
        // These handlers return complete results only. The SDK awaits their
        // first terminal message before returning this response, so output time
        // starts here, separately from the handler's Core deadline.
        let mut body = GuardedBody::new(body, Some(permit), Some(service));
        body.observed_request = observed_request;
        if let Some(deadline) = subscription_deadline {
            body.deadline = Box::pin(tokio::time::sleep_until(deadline));
        }
        Response::from_parts(parts, body)
    }
}

fn unique<'a>(headers: &'a hyper::HeaderMap, name: &str) -> Result<Option<&'a str>, ()> {
    let mut values = headers.get_all(name).iter();
    let Some(first) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(());
    }
    first.to_str().map(Some).map_err(|_| ())
}
fn json_content_type(headers: &hyper::HeaderMap) -> bool {
    let Ok(Some(content)) = unique(headers, header::CONTENT_TYPE.as_str()) else {
        return false;
    };
    let mut parts = content.split(';').map(str::trim);
    parts
        .next()
        .is_some_and(|v| v.eq_ignore_ascii_case("application/json"))
        && parts.all(|v| {
            v.eq_ignore_ascii_case("charset=utf-8") || v.eq_ignore_ascii_case("charset=\"utf-8\"")
        })
}
fn accepts_both(headers: &hyper::HeaderMap) -> bool {
    let Ok(Some(value)) = unique(headers, header::ACCEPT.as_str()) else {
        return false;
    };
    let accepts = |wanted: &str| {
        value.split(',').any(|entry| {
            let mut parts = entry.trim().split(';').map(str::trim);
            let media = parts.next().unwrap_or_default();
            (media.eq_ignore_ascii_case(wanted) || media == "*/*")
                && !parts.any(|p| {
                    p.strip_prefix("q=").is_some_and(|v| {
                        v.parse::<f32>()
                            .map_or(true, |q| !q.is_finite() || q <= 0.0 || q > 1.0)
                    })
                })
        })
    };
    accepts("application/json") && accepts("text/event-stream")
}
// Only authenticated requests reach Core. Keep other HTTP rejections opaque.
fn core_unavailable(error: &alcomd_client::ClientError) -> Response<GuardedBody> {
    let mut response = rejected(StatusCode::SERVICE_UNAVAILABLE);
    if let Some((code, message)) = error.startup_diagnostic() {
        let bytes = serde_json::to_vec(&json!({"error": format!("{code}: {message}")}))
            .expect("static startup message");
        *response.body_mut() = GuardedBody::new(Full::new(Bytes::from(bytes)).boxed(), None, None);
    }
    response
}

fn rejected(status: StatusCode) -> Response<GuardedBody> {
    let mut response = Response::new(GuardedBody::new(
        Full::new(Bytes::from_static(b"{\"error\":\"HTTP request rejected\"}")).boxed(),
        None,
        None,
    ));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    if status == StatusCode::TOO_MANY_REQUESTS {
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, header::HeaderValue::from_static("1"));
    }
    response
}
fn protocol_rejected(status: StatusCode, id: Value, code: i64) -> Response<GuardedBody> {
    let mut response = rejected(status);
    let mut error = json!({"code":code,"message":"MCP request rejected"});
    if code == -32603 {
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        error["data"] = json!({"diagnostic_id":format!("mcp-http-{}-{}",std::process::id(),SEQUENCE.fetch_add(1,std::sync::atomic::Ordering::Relaxed))});
    }
    let bytes = serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"error":error}))
        .expect("bounded JSON values");
    *response.body_mut() = GuardedBody::new(Full::new(Bytes::from(bytes)).boxed(), None, None);
    response
}

struct GuardedBody {
    body: BoxBody<Bytes, Infallible>,
    remaining: usize,
    deadline: Pin<Box<Sleep>>,
    permit: Option<OwnedSemaphorePermit>,
    core: Option<Arc<ProtocolService>>,
    ended: bool,
    observed_request: Option<Arc<observations::Request>>,
}
impl GuardedBody {
    fn new(
        body: BoxBody<Bytes, Infallible>,
        permit: Option<OwnedSemaphorePermit>,
        core: Option<Arc<ProtocolService>>,
    ) -> Self {
        Self {
            body,
            remaining: BODY_LIMIT,
            deadline: Box::pin(tokio::time::sleep(OUTPUT_TIME)),
            permit,
            core,
            ended: false,
            observed_request: None,
        }
    }
    fn finish(&mut self) {
        self.ended = true;
        self.permit.take();
        self.core.take();
        self.observed_request.take();
    }
}
impl Body for GuardedBody {
    type Data = Bytes;
    type Error = io::Error;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        if self.ended {
            return Poll::Ready(None);
        }
        // Timer readiness may lag its absolute deadline until the driver ticks.
        // Ready data must not bypass the bound during that interval.
        if Instant::now() >= self.deadline.deadline() || self.deadline.as_mut().poll(cx).is_ready()
        {
            self.finish();
            return Poll::Ready(Some(Err(io::ErrorKind::TimedOut.into())));
        }
        match Pin::new(&mut self.body).poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    if data.len() > self.remaining {
                        self.finish();
                        return Poll::Ready(Some(Err(io::ErrorKind::InvalidData.into())));
                    }
                    self.remaining -= data.len();
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(None) => {
                self.finish();
                Poll::Ready(None)
            }
            Poll::Ready(Some(Err(error))) => match error {},
            Poll::Pending => Poll::Pending,
        }
    }
    fn is_end_stream(&self) -> bool {
        self.ended || self.body.is_end_stream()
    }
    fn size_hint(&self) -> SizeHint {
        SizeHint::default()
    }
}

struct HttpHandler {
    binding: BoundRequest,
}
impl HttpHandler {
    fn observe_client(&self, context: &RequestContext<RoleServer>) {
        if let Some(request) = &self.binding.observed_request {
            request.client_name(context.meta.client_info().map(|info| info.name));
        }
    }
}
impl ServerHandler for HttpHandler {
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Owned(vec![if self.binding.initializes {
            INITIALIZE_PROTOCOL_VERSION
        } else {
            MCP_PROTOCOL_VERSION
        }])
    }
    fn get_info(&self) -> ServerConfig {
        if self.binding.initializes {
            super::server_info(true, false).with_protocol_version(INITIALIZE_PROTOCOL_VERSION)
        } else {
            super::server_info(true, self.binding.notifications)
        }
    }
    async fn initialize(
        &self,
        params: InitializeRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        let result = super::initialize_info(&params.protocol_version, true)?;
        if let Some(connection) = &self.binding.observed_connection {
            connection.client_name(Some(params.client_info.name));
        }
        Ok(result)
    }
    fn accepted_subscription_filter(
        &self,
        requested: &SubscriptionFilter,
    ) -> Option<SubscriptionFilter> {
        if !self.binding.notifications {
            return None;
        }
        subscriptions::accepted(requested)
    }
    async fn listen(&self, context: rmcp::service::SubscriptionContext) -> Result<(), ErrorData> {
        self.observe_client(context.request_context());
        let (prepared, deadline) = self
            .binding
            .subscription
            .lock()
            .await
            .take()
            .ok_or_else(super::unsupported_method)?;
        let _stream = self
            .binding
            .observed_request
            .as_ref()
            .and_then(|r| r.stream());
        // Give the SDK time to write the terminal result within the same hard
        // HTTP deadline, even when the timer and body are polled together.
        prepared
            .run(context, deadline - SUBSCRIPTION_FINAL_FRAME_RESERVE)
            .await
    }
    fn get_tool(&self, name: &str) -> Option<Tool> {
        tools::builtin_definition(name).ok().flatten()
    }
    async fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, ErrorData> {
        self.observe_client(&context);
        let bound = self.binding.clone();
        tokio::select! {
            biased;
            () = context.ct.cancelled() => return Err(ErrorData::internal_error("MCP request cancelled",None)),
            result = tokio::time::timeout_at(bound.deadline, bound.service.ensure_current()) => {
                result.map_err(|_| ErrorData::internal_error("Core connection timed out",None))??;
            },
        }
        Ok(DiscoverResult::from_server_info(
            vec![MCP_PROTOCOL_VERSION],
            ServerHandler::get_info(self),
        ))
    }
    async fn list_tools(
        &self,
        params: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.observe_client(&context);
        let bound = self.binding.clone();
        let response = tokio::time::timeout_at(
            bound.deadline,
            bound.service.handle_request(
                ClientRequest::ListToolsRequest(RequestOptionalParam {
                    method: Default::default(),
                    params,
                    extensions: Default::default(),
                }),
                context,
            ),
        )
        .await
        .map_err(|_| ErrorData::internal_error("Core connection timed out", None))??;
        match response {
            ServerResult::ListToolsResult(value) => Ok(value),
            _ => Err(super::unsupported_method()),
        }
    }
    async fn call_tool(
        &self,
        params: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        self.observe_client(&context);
        let bound = self.binding.clone();
        // A source change after lookup cannot turn a keyless read into a persistent action.
        // Conservatively retain unknown-write semantics when reserved write controls exist.
        let writing = match bound.call_writes.clone()? {
            Some(writes) => writes,
            None => {
                let builtin = tools::builtin_definition(params.name.as_ref())?
                    .ok_or_else(super::unsupported_method)?;
                // Builtins retain their existing fixed execution contracts, including denied calls.
                !builtin
                    .annotations
                    .and_then(|a| a.read_only_hint)
                    .unwrap_or(false)
            }
        } || params
            .arguments
            .as_ref()
            .is_some_and(|a| a.contains_key("idempotency_key"));
        let response = tokio::time::timeout_at(
            bound.deadline,
            bound.service.handle_request(
                ClientRequest::CallToolRequest(Request::new(params)),
                context,
            ),
        )
        .await;
        match response {
            Err(_) => {
                let core = bound.service.core.lock().await.take();
                let dispatched = core
                    .as_ref()
                    .is_some_and(AlcomdClient::has_dispatched_write);
                Ok(CallToolResponse::Complete(tools::interrupted(
                    writing && dispatched,
                )))
            }
            Ok(Ok(ServerResult::CallToolResult(value))) => Ok(CallToolResponse::Complete(value)),
            Ok(Err(error)) => Err(error),
            _ => Err(super::unsupported_method()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn output_deadline_precedes_ready_data_without_waiting_for_timer_tick() {
        let mut body = GuardedBody::new(Full::new(Bytes::from_static(b"late")).boxed(), None, None);
        body.deadline.as_mut().reset(Instant::now());
        assert_eq!(
            body.collect()
                .await
                .expect_err("ready data cannot overtake the absolute deadline")
                .kind(),
            io::ErrorKind::TimedOut
        );
    }

    #[tokio::test]
    async fn closing_response_keeps_receive_half_until_peer_finishes_sending() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("owned TCP listener");
        let mut client = tokio::net::TcpStream::connect(listener.local_addr().expect("address"))
            .await
            .expect("client");
        let (mut server, _) = listener.accept().await.expect("server");
        client
            .write_all(&[b'x'; 8192])
            .await
            .expect("pending rejected input");
        let finishing = tokio::spawn(async move {
            finish_stream(&mut server, false).await;
        });
        let mut byte = [0u8; 1];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), client.read(&mut byte))
                .await
                .expect("server FIN deadline")
                .expect("clean server FIN"),
            0
        );
        assert!(
            !finishing.is_finished(),
            "receive half dropped while peer still has rejected input to finish"
        );
        client
            .write_all(b"remaining rejected input")
            .await
            .expect("peer receive half remains open");
        client.shutdown().await.expect("client FIN");
        tokio::time::timeout(Duration::from_secs(2), finishing)
            .await
            .expect("peer FIN releases connection")
            .expect("join");
    }

    #[tokio::test]
    async fn truncated_output_is_a_transport_error_and_releases_the_request_slot() {
        let slots = Arc::new(Semaphore::new(1));
        let permit = slots.clone().try_acquire_owned().expect("test slot");
        let mut body = GuardedBody::new(
            Full::new(Bytes::from_static(b"oversize")).boxed(),
            Some(permit),
            None,
        );
        body.remaining = 3;
        assert_eq!(
            body.collect()
                .await
                .expect_err("cannot truncate into success")
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(slots.available_permits(), 1);

        let permit = slots.clone().try_acquire_owned().expect("released slot");
        let mut body = GuardedBody::new(
            Full::new(Bytes::from_static(b"late")).boxed(),
            Some(permit),
            None,
        );
        body.deadline
            .as_mut()
            .reset(Instant::now() - Duration::from_millis(1));
        assert_eq!(
            body.collect()
                .await
                .expect_err("deadline cannot become clean EOF")
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(slots.available_permits(), 1);
    }

    #[tokio::test]
    async fn dropping_a_response_releases_the_request_slot() {
        let slots = Arc::new(Semaphore::new(1));
        let permit = slots.clone().try_acquire_owned().expect("test slot");
        let body = GuardedBody::new(
            Full::new(Bytes::from_static(b"response")).boxed(),
            Some(permit),
            None,
        );
        assert_eq!(slots.available_permits(), 0);
        drop(body);
        assert_eq!(slots.available_permits(), 1);
    }

    #[test]
    fn media_admission_never_accepts_ambiguous_values() {
        let mut headers = hyper::HeaderMap::new();
        for accept in [
            "application/json",
            "application/json,text/event-stream;q=0",
            "*/*;q=NaN",
            "*/*;q=2",
        ] {
            headers.insert(header::ACCEPT, accept.parse().expect("header"));
            assert!(!accepts_both(&headers));
        }
        headers.insert(
            header::ACCEPT,
            "application/json,text/event-stream;q=0.5"
                .parse()
                .expect("header"),
        );
        assert!(accepts_both(&headers));
        headers.insert(
            header::CONTENT_TYPE,
            "application/json; charset=utf-8".parse().expect("header"),
        );
        assert!(json_content_type(&headers));
        headers.append(header::CONTENT_TYPE, "text/plain".parse().expect("header"));
        assert!(!json_content_type(&headers));
    }
}
