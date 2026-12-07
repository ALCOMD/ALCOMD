use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::{process::Command, time::timeout};

const DEADLINE: Duration = Duration::from_secs(10);

#[tokio::test]
async fn http_executable_reports_loopback_listener() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd-mcp"));
    command
        .args(["serve", "--port", "0"])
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
    assert!(response.starts_with("HTTP/1.1 415"));
    assert!(!response.to_ascii_lowercase().contains("www-authenticate"));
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
