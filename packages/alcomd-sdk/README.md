# ALCOMD TypeScript SDK

`@alcomd/sdk` exposes browser-safe RPC types and the method catalogue. Desktop Node.js 24 applications connect through `@alcomd/sdk/node` and the native bridge packaged for their operating system. The bridge uses the current operating-system user's authority. Run it only in applications that should operate ALCOMD as that user.

```ts
import { AlcomdSdkError, connect, type AlcomdClient } from "@alcomd/sdk/node";

let client: AlcomdClient | undefined;
try {
    client = await connect({ clientName: "My Desktop Client" });
    const status = await client.request("system.status", {});
    console.log(status.state);
} catch (error) {
    if (error instanceof AlcomdSdkError) {
        console.error(error.code ?? error.kind);
    } else {
        throw error;
    }
} finally {
    client?.close();
}
```

Each command connection runs one request at a time. Use separate connections for concurrent requests. When a write may have reached Core and the SDK cannot confirm its result, Node reports code `write_outcome_unknown` with `outcomeUnknown: true`. Reconnect and submit the original input and idempotency key when the method supports recovery. The SDK does not replay writes automatically.

Use `clientName` for the application's display name. The first successful named connection registers the application if its installer did not register it. Core groups connections that report the same name and keeps the catalog entry when the application goes offline. Fetch the catalog with `client.request("clients.catalog.list", {})`.

An installer can call `client.request("clients.catalog.declare", { installed: true })` after connecting with the application's name. Use `installed: false` during uninstall. The result reports the resulting catalog registration. After an interrupted declaration, reconnect with the same name and resubmit the intended state. Installers can also use `alcomd client declare --name "My Desktop Client" --installed true` or pass `false` during uninstall. Use the same name across the installer, uninstaller and application.

`subscribeEvents({ cursor })` opens a separate connection and returns the Core receipt and an async iterable for its notifications. When the receipt requires a resync, load fresh authoritative state before applying notifications. Retain the cursor only after consuming its batch. To recover after a disconnect, open another subscription with that cursor. Close the subscription when the consumer no longer needs it.

Build and install the local archive on Windows x64, Linux x64 or macOS arm64. Run the following commands from the workspace root. Use `alcomd-sdk-bridge.exe` as the bridge executable on Windows.

```text
cargo build --locked --release --bin alcomd-sdk-bridge
npm run pack:local --workspace @alcomd/sdk -- --bridge ../../target/release/alcomd-sdk-bridge
npm install /absolute/path/to/alcomd-sdk-0.1.0-<platform>-<arch>.tgz
```

Run the install command in your application. The first two commands create a local development archive under the workspace's `target/m10-sdk` directory. The bridge can initialize the current account from a verified ALCOMD installation on the first connection. If your installer manages an AppImage, invoke the verified image by its absolute path with `--start-core` as its only argument, then connect. Trusted development setups can supply an absolute `helperPath` to `connect`.

## Following operation progress

Read `operations.get` with the accepted operation ID. Render one bar using
`progress.overallPercent`. If it is absent, show the current activity without estimating a percentage.
The package counters describe preparation. Only a successful operation has finished the project commit.

```ts
const summary = await client.request("operations.get", { operationId });
const progress = summary.progress;
console.log(summary.state, progress?.overallPercent, progress?.packageActivity);
if (showDetails && (progress?.unit === "packages" || progress?.unit === "tasks")) {
    const detail = await client.request("operations.get", { operationId, includeProgressItems: true });
    console.log(detail.progress?.items ?? detail.progress?.children);
}
```

Refresh on `operation.progress` and state changes. Deduplicate events by sequence. Compare
`operation.revision` first and then `operation.progress.revision`. Use only the operation revision
for cancellation. Read a fresh snapshot after reconnecting. List responses omit item details.

Show `completed` and `unit` alongside an indeterminate bar when the total is unknown, including during `file_inventory`.
For `resource_lock`, `unity` and `extension_backend` waits, keep the last overall checkpoint and hide the previous phase's counters.
The `completed`, `total` and `unit` fields describe the current phase. A unit of `tasks` counts
finished children. Core applies their weights when computing the overall percentage.

Bulk refresh, repository list review and import, and Unity editor discovery keep their own
typed responses. Subscribe before calling the method. Use `batchTag` from `@alcomd/sdk`
to associate an in-flight request with its `operation.created` event.

```ts
const method = "projects.refreshAll";
const idempotencyKey = crypto.randomUUID();
const tag = await batchTag(method, idempotencyKey);
// In the event handler for this request
if (event.kind === "operation.created" && event.aggregateKind === "operation"
    && event.payload.kind === method && event.payload.batchTag === tag) {
    const task = await client.request("operations.get", { operationId: event.aggregateId });
    console.log(task.progress?.overallPercent);
}
```

Process the typed result even if the call finishes before a notification arrives.
See [batch semantics](../../specs/rpc/alcomd-rpc-v1.md#批量任务) for recovery and cancellation.

## Manual import

Use `import.preview` with `sourceRoot`, `source` and `category`. After review, pass the same selection and `planDigest` to `import.apply`. See the [request and result schemas](../../specs/rpc/import-v1.schema.json).

## Product updates

Read `productUpdate.status` first. `idle`, `windowsInstaller` and `debianPackage` allow a check. For DEB, disconnect on `restarting`. The desktop user authorizes APT to install the verified update. For an MSI installation, Core selects the matching signed MSI. Windows Installer preserves the original scope and folder. The `installerOpen` state means the user still controls installation.

Stop polling on `microsoftStore`, `macosBundle` or `unsupported`. Direct users to Microsoft Store or the desktop app's Sparkle check on macOS. Isolated or unrecognized installations have no update flow.

Call `productUpdate.check` with an empty object. Poll `productUpdate.status` and pass the available version to `productUpdate.download`. Use `productUpdate.cancel` to stop a check or download. After explicit user approval, pass the ready version and `confirm: true` to `productUpdate.install`. The result describes the shared Core session. Handoff does not guarantee installation. See the [update schema](../../specs/rpc/product-update-v1.schema.json).
