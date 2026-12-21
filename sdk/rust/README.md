# ALCOMD native Rust SDK

Use `alcomd-client` with the wire DTOs in `alcomd-protocol`. [The native method catalogue](../../specs/rpc/native-sdk-v1.methods.json)
maps each supported RPC method to its Rust function, capability, request schema and response schema.

```rust
use alcomd_client::{AlcomdClient, ClientConfig};

let mut client = AlcomdClient::connect(
    ClientConfig::for_installed_core().with_client_name("my-desktop-app"),
).await?;
let status = client.system_status().await?;
let first_page = client.projects_list(None, Some(25)).await?;
# Ok::<(), alcomd_client::ClientError>(())
```

For another repository, pin the ALCOMD Git revision or use a local checkout as a Cargo path dependency.
The standalone [example](examples/native-client) can be built from a separate directory with those
same dependencies. Use `probe` to connect to an installed Core and `probe-running` to connect without
starting it.

The first connection can initialize the current account through a verified ALCOMD installation.
If your installer manages an AppImage, invoke the verified image by its absolute path with
`--start-core` as its only argument, then connect to Core. This starts the portable runtime and
publishes the account registration without opening the desktop.

```toml
[dependencies]
alcomd-client = { git = "https://github.com/ALCOMD/ALCOMD.git", rev = "<tested-commit-sha>" }
alcomd-protocol = { git = "https://github.com/ALCOMD/ALCOMD.git", rev = "<tested-commit-sha>" }
```

Windows x86-64, Linux x86-64 and macOS arm64 use per-user local IPC. Official and external native
desktop apps run with that system user's Core authority. Each app must keep the connection out of
untrusted pages, WebViews and extensions. MCP authentication and the Extension API have their own
contracts.

Capabilities describe support on the negotiated RPC version. For live updates use
`EventSubscription::connect` and resume from the last cursor the app handled. Inspect
`ClientError::Remote` for a stable RPC code. An interrupted write may already have been accepted.
Recover by querying its operation or explicitly reusing the same idempotency key and request parameters.

## 手动导入

调用 `AlcomdClient::import_preview` 获取所选目录及类别的摘要。用户确认后使用 `import_apply` 提交同一选择和摘要。见[导入合同](../../specs/rpc/import-v1.schema.json)。

## 产品更新

先调用 `AlcomdClient::product_update_status`。收到 `ProductUpdateStatus::Idle`、`WindowsInstaller` 或 `DebianPackage` 时，可调用 `product_update_check`，按 `Available` 给出的版本调用 `product_update_download`。检查与下载期间可调用 `product_update_cancel`。用户明确确认 `Ready` 中的版本后，才可调用 `product_update_install`。MSI 由 Windows Installer 按原范围与目录升级。`InstallerOpen` 仅表示已打开安装器。

DEB 返回 `Restarting` 后断开，由桌面用户授权 APT 升级。收到 `MicrosoftStore`、`MacosBundle` 或 `Unsupported` 后停止轮询。前两种分别提示使用 Microsoft Store 或官方 GUI 的 Sparkle。见[产品更新合同](../../specs/rpc/alcomd-rpc-v1.md#产品更新)。
