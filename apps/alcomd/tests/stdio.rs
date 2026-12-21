use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::{process::Command, time::timeout};

const DEADLINE: Duration = Duration::from_secs(10);

#[tokio::test]
async fn http_executable_reports_loopback_listener() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd"));
    command
        .args(["mcp", "--no-start-daemon", "serve", "--port", "0"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn().expect("owned HTTP adapter");
    let mut stderr = BufReader::new(child.stderr.take().expect("stderr"));
    let mut line = String::new();
    timeout(DEADLINE, stderr.read_line(&mut line))
        .await
        .expect("listener deadline")
        .expect("listener URL");
    let address: std::net::SocketAddr = line
        .trim()
        .strip_prefix("http://")
        .and_then(|v| v.strip_suffix("/mcp"))
        .expect("plain loopback URL")
        .parse()
        .expect("bound address");
    assert_eq!(address.ip(), std::net::Ipv4Addr::LOCALHOST);
    let mut stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("own listener");
    stream.write_all(format!("POST /mcp HTTP/1.1\r\nHost: {address}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await.expect("unauthenticated request");
    let mut response = String::new();
    timeout(DEADLINE, stream.read_to_string(&mut response))
        .await
        .expect("HTTP deadline")
        .expect("response");
    assert!(response.starts_with("HTTP/1.1 401"));
    assert!(
        response
            .to_ascii_lowercase()
            .contains("www-authenticate: bearer")
    );
    let header = alcomd::loopback_authorization(address.port())
        .await
        .expect("receive from another process under this account");
    let authenticated = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("HTTP client")
        .post(line.trim())
        .header("Authorization", header.clone())
        .send()
        .await
        .expect("verify credential");
    assert_eq!(authenticated.status(), 415);
    let output = Command::new(env!("CARGO_BIN_EXE_alcomd"))
        .args([
            "mcp",
            "connect",
            "--port",
            &address.port().to_string(),
            "--",
        ])
        .arg(std::env::current_exe().expect("test client"))
        .args(["--exact", "private_client", "--ignored"])
        .env("TEST_MCP_URL", line.trim())
        .kill_on_drop(true)
        .output()
        .await
        .expect("launch local client");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    let token = &header.to_str().expect("ASCII credential")[7..];
    assert!(!String::from_utf8_lossy(&output.stdout).contains(token));
    assert!(!String::from_utf8_lossy(&output.stderr).contains(token));
    child.kill().await.expect("stop only owned adapter process");
    timeout(DEADLINE, child.wait())
        .await
        .expect("adapter exit deadline")
        .expect("adapter exit");
    let mut rest = String::new();
    stderr
        .read_to_string(&mut rest)
        .await
        .expect("remaining stderr");
    assert!(rest.is_empty());
    let mut stdout = Vec::new();
    child
        .stdout
        .take()
        .expect("stdout")
        .read_to_end(&mut stdout)
        .await
        .expect("stdout EOF");
    assert!(stdout.is_empty());
}

#[tokio::test]
#[ignore = "invoked as a private subprocess by http_executable_reports_loopback_listener"]
async fn private_client() {
    let token = std::env::var("ALCOMD_MCP_BEARER_TOKEN").expect("launched by connect");
    assert!(!std::env::args().any(|arg| arg.contains(&token)));
    let status = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("HTTP client")
        .post(std::env::var("TEST_MCP_URL").expect("test endpoint"))
        .bearer_auth(token)
        .send()
        .await
        .expect("exchange")
        .status();
    assert_eq!(status, 415);
}
