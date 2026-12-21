//! Listener-scoped delegation. The account check is performed by local IPC,
//! not by a client-reported name or the source address of an HTTP connection.
use alcomd_platform::mcp_credentials;
use hyper::{
    HeaderMap,
    header::{AUTHORIZATION, HeaderValue},
};
use rustls::crypto::aws_lc_rs;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    task::JoinSet,
    time::timeout,
};

const TOKEN_LEN: usize = 64;
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_HANDOFFS: usize = 8;

pub(super) struct Token {
    text: [u8; TOKEN_LEN],
    active: AtomicBool,
}

impl Token {
    fn generate() -> io::Result<Self> {
        let mut random = [0; TOKEN_LEN / 2];
        aws_lc_rs::default_provider()
            .secure_random
            .fill(&mut random)
            .map_err(|_| io::Error::other("cannot initialize MCP listener credentials"))?;
        let mut text = [0; TOKEN_LEN];
        let digits = b"0123456789abcdef";
        for (pair, byte) in text.chunks_exact_mut(2).zip(random) {
            pair[0] = digits[usize::from(byte >> 4)];
            pair[1] = digits[usize::from(byte & 15)];
        }
        Ok(Self {
            text,
            active: AtomicBool::new(true),
        })
    }

    pub(super) fn revoke(&self) {
        self.active.store(false, Ordering::Release);
    }

    pub(super) fn accepts(&self, headers: &HeaderMap) -> bool {
        let Ok(Some(header)) = super::unique(headers, AUTHORIZATION.as_str()) else {
            return false;
        };
        let Some((scheme, value)) = header.split_once(' ') else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case("Bearer") || value.len() != TOKEN_LEN {
            return false;
        }
        // Compare digests, so a prefix match cannot reveal the credential's bytes.
        let sha256 = aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256
            .tls13()
            .expect("TLS 1.3 suite")
            .common
            .hash_provider;
        sha256.hash(value.as_bytes()).as_ref() == sha256.hash(&self.text).as_ref()
            && self.active.load(Ordering::Acquire)
    }
}

pub(super) struct Channel {
    listener: mcp_credentials::Listener,
    pub(super) token: Arc<Token>,
}

impl Channel {
    pub(super) fn bind(port: u16) -> io::Result<Self> {
        Ok(Self {
            listener: mcp_credentials::bind(port)?,
            token: Arc::new(Token::generate()?),
        })
    }

    pub(super) async fn serve(mut self) -> io::Result<()> {
        let mut tasks = JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept(), if tasks.len() < MAX_HANDOFFS => {
                    let mut stream = accepted?;
                    let token = self.token.clone();
                    tasks.spawn(async move {
                        // Wait for a read acknowledgement before closing a Windows pipe.
                        // Failure of one client cannot affect the listening service.
                        let _ = timeout(HANDOFF_TIMEOUT, async {
                            stream.write_all(&token.text).await?;
                            stream.read_u8().await
                        }).await;
                    });
                }
                _ = tasks.join_next(), if !tasks.is_empty() => {}
            }
        }
    }
}

/// Obtain the sensitive Authorization header for the current account's listener.
/// Use only on requests to that exact loopback port. Disable proxies and redirects.
/// Reacquire after restarting the listener. Never log or persist this value.
pub async fn loopback_authorization(port: u16) -> io::Result<HeaderValue> {
    if port == 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut token = [0; TOKEN_LEN];
    timeout(HANDOFF_TIMEOUT, async {
        let mut stream = mcp_credentials::connect(port).await?;
        stream.read_exact(&mut token).await?;
        stream.write_u8(1).await
    })
    .await??;
    if !token.iter().all(u8::is_ascii_hexdigit) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut header = HeaderValue::from_bytes(&[&b"Bearer "[..], &token].concat())
        .map_err(|_| io::ErrorKind::InvalidData)?;
    header.set_sensitive(true);
    Ok(header)
}
