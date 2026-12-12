// Windows integration with an isolated, per-run Core and the packaged official WebView2 UI.
// Build the extension_desktop test with --features tauri/custom-protocol --no-run and pass its executable.
import { strict as assert } from "node:assert";
import { spawn, spawnSync } from "node:child_process";
import { access, mkdir, mkdtemp, readFile, realpath } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { fileURLToPath } from "node:url";

assert.equal(process.platform, "win32", "This test requires Windows WebView2");
const target = await realpath(fileURLToPath(new URL("../../../target", import.meta.url)));
const testBinary = await realpath(process.argv[2]);
assert.equal(dirname(testBinary), join(target, "debug", "deps"));
assert.match(basename(testBinary), /^extension_desktop-[0-9a-f]+\.exe$/);
const coreBinary = join(target, "debug", "alcomd.exe");
await access(coreBinary);
const root = await mkdtemp(join(target, "extension-desktop-"));
console.info("Desktop evidence", root);
const webview = join(root, "webview");
const data = join(root, "core");
const fixture = spawnSync("cargo", [
    "test", "--locked", "-p", "alcomd-testing", "--test", "native_extension",
    "--", "--ignored", "--exact", "prepare_desktop_text_fixture"
], {
    cwd: dirname(target), windowsHide: true, stdio: "inherit",
    env: { ...process.env, ALCOMD_TEST_EXTENSION_WINDOW: root }
});
if (fixture.error) throw fixture.error;
assert.equal(fixture.status, 0, "Could not prepare the native page test fixture");
await Promise.all([mkdir(webview), mkdir(data), access(join(root, "inputs", "text.alcomdextension"))]);
const env = { ...process.env, TMP: root, TEMP: root, APPDATA: root, LOCALAPPDATA: root, USERPROFILE: root };
const options = { env, cwd: root, windowsHide: true, stdio: ["ignore", "inherit", "inherit"] };
const core = spawn(coreBinary, ["--data-dir", data], options);
let windowProcess;
const alive = (child) => child && child.exitCode === null && child.signalCode === null;
const stop = async (child) => {
    if (!alive(child)) return;
    const exited = new Promise((resolve) => child.once("exit", resolve));
    child.kill();
    await exited;
};
async function ownedFile(path) {
    for (let start = Date.now(); Date.now() - start < 30000; ) {
        assert(alive(core), "Isolated Core stopped. Check for an active instance before retrying.");
        if (windowProcess) assert(alive(windowProcess), "The test window stopped during startup");
        try { await access(path); return; }
        catch (error) { if (error.code !== "ENOENT") throw error; }
        await wait(100);
    }
    throw new Error("Timed out waiting for " + path);
}
try {
    // Core acquires the account's exclusive instance mutex before it creates this new database.
    // Never start the window if another Core owns the account pipe.
    await ownedFile(join(data, "state.db"));
    assert(alive(core));
    windowProcess = spawn(testBinary, ["--exact", "native_extension_window", "--ignored", "--nocapture"], {
        ...options,
        env: {
            ...env, ALCOMD_TEST_EXTENSION_WINDOW: root, WEBVIEW2_USER_DATA_FOLDER: webview,
            WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--disable-background-networking"
        }
    });
    core.once("exit", () => { if (alive(windowProcess)) windowProcess.kill(); });
    const exitCode = await new Promise((resolve, reject) => {
        const timeout = setTimeout(() => reject(new Error("Timed out waiting for the packaged window")), 60000);
        windowProcess.once("exit", (code) => { clearTimeout(timeout); resolve(code); });
    });
    assert(alive(core));
    assert.equal(exitCode, 0, "The isolated window stopped before the probe completed");
    const report = JSON.parse(await readFile(join(root, "result.json"), "utf8"));
    console.info(report);
    assert.equal(report.passed, true);
} finally {
    await stop(windowProcess);
    await stop(core);
}
