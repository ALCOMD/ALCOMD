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

An installer can call `client.request("clients.catalog.declare", { installed: true })` after connecting with the application's name. Use `installed: false` during uninstall. The result reports the resulting catalog registration. After an interrupted declaration, reconnect with the same name and resubmit the intended state. Installers can also use `alcomd-cli client declare --name "My Desktop Client" --installed true` or pass `false` during uninstall. Use the same name across the installer, uninstaller and application.

`subscribeEvents({ cursor })` opens a separate connection and returns the Core receipt and an async iterable for its notifications. When the receipt requires a resync, load fresh authoritative state before applying notifications. Retain the cursor only after consuming its batch. To recover after a disconnect, open another subscription with that cursor. Close the subscription when the consumer no longer needs it.

Build and install the local archive on Windows x64, Linux x64 or macOS arm64. Run the following commands from the workspace root. Use `alcomd-sdk-bridge.exe` as the bridge executable on Windows.

```text
cargo build --locked --release --bin alcomd-sdk-bridge
npm run pack:local --workspace @alcomd/sdk -- --bridge ../../target/release/alcomd-sdk-bridge
npm install /absolute/path/to/alcomd-sdk-0.1.0-<platform>-<arch>.tgz
```

Run the install command in your application. The first two commands create a local development archive under the workspace's `target/m10-sdk` directory. The bridge can initialize the current account from a verified ALCOMD installation on the first connection. If your installer manages an AppImage, invoke the verified image by its absolute path with `--start-core` as its only argument, then connect. Trusted development setups can supply an absolute `helperPath` to `connect`.
