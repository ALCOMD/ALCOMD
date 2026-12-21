use std::process::Output;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::timeout;

async fn invoke(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd-core"));
    command.args(args).kill_on_drop(true);
    timeout(Duration::from_secs(10), command.output())
        .await
        .expect("argument handling must not start the daemon")
        .expect("launch Core")
}

#[tokio::test]
async fn daemon_binary_accepts_download_and_rejects_initializer_commands() {
    let version = invoke(&["--version"]).await;
    assert!(version.status.success());
    assert!(version.stderr.is_empty());
    assert_eq!(
        String::from_utf8(version.stdout).expect("version").trim(),
        concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"))
    );

    let download = invoke(&["download-product-update", "--help"]).await;
    assert!(download.status.success());
    assert!(download.stderr.is_empty());
    assert!(
        String::from_utf8(download.stdout)
            .expect("download help")
            .contains("--download-directory")
    );

    for command in ["initialize", "verify"] {
        let rejected = invoke(&[command, "--help"]).await;
        assert_eq!(rejected.status.code(), Some(2));
        assert!(rejected.stdout.is_empty());
        assert!(!rejected.stderr.is_empty());
    }
}
