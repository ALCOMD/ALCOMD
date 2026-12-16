import { selectSettingsSection } from "./settings-sections";
import { selectRestoreBackup } from "./restore-project-actions";
import { expect, test, type Locator, type Page } from "@playwright/test";
import type { Operation } from "@alcomd/sdk";
import { createTranslator } from "../../src/i18n";
import { expectRequestError } from "./request-error-assertions";

const projectId = "00000000-0000-4000-8000-000000000101";
const operationId = "00000000-0000-4000-8000-000000000105";
const restoredProjectId = "00000000-0000-4000-8000-000000000109";

test.use({ viewport: { width: 1440, height: 900 } });

test("backup creation starts at the configured directory and accepts a different folder and ZIP name", async ({ page }) => {
    const directory = "D:\\归档\\Unity Backups";
    await open(page, "/projects", "h3-create=1&backup-directory=" + encodeURIComponent(directory));
    await page.getByRole("button", { name: "Backups", exact: true }).first().click();
    const dialog = page.locator("md-dialog[open]");
    await expect(dialog.getByRole("heading", { name: "Create backup", exact: true })).toBeVisible();
    await expect(page).toHaveURL(/\/projects$/);
    const fileName = dialog.getByRole("textbox", { name: "File name", exact: true });
    const folder = dialog.getByRole("textbox", { name: "Save location", exact: true });
    await expect(folder).toHaveValue(directory);
    await expect(fileName).toHaveValue(/\.zip$/);
    const suggestedName = await fileName.inputValue();
    await expect(dialog.locator(".dialog-summary")).toHaveCount(0);
    expect(await requests(page, "backups.create")).toEqual([]);
    await dialog.getByRole("button", { name: "Choose directory", exact: true }).click();
    await expect(folder).toHaveValue("C:\\Fixture\\Avatar");
    await expect(fileName).toHaveValue(suggestedName);
    await fileName.fill("");
    await expect(dialog.getByRole("button", { name: "Create backup", exact: true })).toBeDisabled();
    expect(await page.evaluate(() => window.nativePickerRequests.at(-1))).toEqual({ kind: "directory", currentPath: directory });
    await fileName.fill("subfolder/Archive");
    await expect(dialog.getByText("Enter a file name without a folder path.", { exact: true }).filter({ visible: true })).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Create backup", exact: true })).toBeDisabled();
    await fileName.fill("项目 Archive");
    await dialog.getByRole("button", { name: "Create backup", exact: true }).click();
    await expect(dialog.locator(".operation-follow")).toContainText("running");
    expect(await requests(page, "backups.create")).toEqual([{
        method: "backups.create",
        params: { projectId, expectedRevision: 2, compressionMode: "fast", excludeVpmPackages: false, includeLibrary: false,
            destinationFile: "C:\\Fixture\\Avatar\\项目 Archive.zip", idempotencyKey: expect.any(String) }
    }]);
    await state(page, "succeeded");
    await page.getByRole("button", { name: "View operation", exact: true }).click();
    await expect(page).toHaveURL(new RegExp("/operations/" + operationId + "$"));
    expect(await requests(page, "backups.create")).toHaveLength(1);
});

test("Tasks preserve their Core pagination cursor", async ({ page }) => {
    await open(page, "/operations", "h3-pages=1");
    await page.getByRole("button", { name: "Load more", exact: true }).click();
    await expect(page.getByRole("table", { name: "Tasks", exact: true }).getByRole("row")).toHaveCount(3);
    expect((await requests(page, "operations.list")).filter((request) => request.params.cursor !== undefined)).toEqual([
        { method: "operations.list", params: { cursor: { createdAtMs: 1_700_000_000_000, operationId }, activeOnly: false } }
    ]);
    await expect(page.getByRole("button", { name: "Load more", exact: true })).toHaveCount(0);
});

for (const locale of ["en-US", "zh-CN", "ja-JP"] as const) {
    test(`extension tasks distinguish reported progress from unknown effects in ${locale}`, async ({ page }) => {
        const t = createTranslator(locale);
        await open(page, "/operations", "locale=" + locale);
        const tasks = page.getByRole("table", { name: t("Tasks"), exact: true });
        await expect(tasks).toBeVisible();
        await page.evaluate(() => {
            const { progress, ...task } = window.h3Operation;
            window.h3Operation = {
                ...task, kind: "extensions.invoke", revision: task.revision + 1,
                progress: { revision: 1, overallPercent: 37, phase: "extension_report" },
                result: { source: "extension_report", outcome: "started", progress: 37 }
            } satisfies Operation<"extensions.invoke">;
        });
        await expect(tasks).toContainText(t("Extension task"));
        await expect(tasks).toContainText(t("Extension report"));
        await expect(tasks).toContainText("37%");
        await tasks.getByRole("button", { name: t("View operation"), exact: true }).click();
        const follow = page.locator(".operation-follow");
        await expect(follow).toContainText(t("Extension report"));
        await expect(follow.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "37");
        await expect(follow.getByRole("progressbar")).toHaveAttribute("aria-valuemax", "100");
        await page.evaluate(() => {
            const task = window.h3Operation;
            window.h3Operation = {
                ...task, kind: "extensions.invoke", revision: task.revision + 1, state: "failed",
                errorCode: "write_outcome_unknown", result: { source: "core_observation", outcome: "unknown" }
            } satisfies Operation<"extensions.invoke">;
        });
        await expect(follow).toContainText(t("Core observation"));
        await expect(follow).toContainText(t("Outcome unknown"));
        await expect(follow.getByRole("progressbar")).toHaveCount(0);
        const alert = page.getByRole("alert");
        await expect(alert).toContainText("write_outcome_unknown");
        await expect(alert).toContainText(t("Core could not confirm whether the extension finished. Check for changes before running this task again."));
        await expect(alert).not.toContainText(t("The write result is unknown. Retry with the same details to recover the original request."));
        await expect(page.getByRole("button", { name: t("Cancel operation"), exact: true })).toBeDisabled();
        await page.goBack();
        await expect(tasks).toContainText(t("Outcome unknown"));
        await expect(tasks).toContainText(t("Core observation"));
        await expect(tasks).not.toContainText("37%");
    });
}

test("operation detail retries a failed progress read on the same ID and keeps terminal failures visible", async ({ page }) => {
    await open(page, `/operations/${operationId}`);
    await expect(page.locator(".operation-follow")).toContainText("running");
    await page.evaluate(() => { window.h3ReadError = "daemon_unavailable"; window.h3Operation = { ...window.h3Operation, revision: window.h3Operation.revision + 1 }; });
    await expect(page.getByRole("button", { name: "Retry", exact: true })).toBeVisible();
    await expect(page.locator(".operation-follow")).not.toContainText("temporarily unavailable");
    await page.evaluate(() => { window.h3ReadError = undefined; });
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    await expect.poll(async () => (await requests(page, "operations.get")).length).toBeGreaterThanOrEqual(3);
    await expect(page.locator(".operation-follow")).not.toContainText("temporarily unavailable");
    await page.evaluate(() => { window.h3Operation = { ...window.h3Operation, state: "failed", errorCode: "backup_invalid_archive", diagnosticId: "d".repeat(500) }; });
    const error = page.getByRole("alert");
    await expectRequestError(error, "backup_invalid_archive");
    await expect(error).toContainText("d".repeat(500));
    await expect(page.getByRole("button", { name: "Cancel operation", exact: true })).toBeDisabled();
    expect((await requests(page, "operations.get")).every((request) => request.params.operationId === operationId)).toBe(true);
    const box = await error.boundingBox();
    expect(box!.x + box!.width).toBeLessThanOrEqual(1440);
    expect(await requests(page, "operations.cancel")).toEqual([]);
});

test("cancellation failure stays in its dialog and a retry uses the latest revision without claiming rollback", async ({ page }) => {
    await open(page, `/operations/${operationId}`, "h3-cancel-conflict=1");
    await page.getByRole("button", { name: "Cancel operation", exact: true }).click();
    const dialog = page.locator("md-dialog[open]");
    await expect(dialog.getByRole("heading", { name: "Request cancellation?", exact: true })).toBeVisible();
    await dialog.getByRole("button", { name: "Confirm", exact: true }).click();
    await expectRequestError(dialog.getByRole("alert"), "resource_revision_conflict");
    const prior = (await requests(page, "operations.get")).length;
    await page.evaluate(() => { window.h3Operation = { ...window.h3Operation, revision: 10 }; });
    await expect.poll(async () => (await requests(page, "operations.get")).length).toBeGreaterThan(prior);
    await dialog.getByRole("button", { name: "Confirm", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    await expect(page.locator(".operation-follow")).toContainText("cancelling");
    expect(await requests(page, "operations.cancel")).toEqual([
        { method: "operations.cancel", params: { operationId, expectedRevision: 3 } },
        { method: "operations.cancel", params: { operationId, expectedRevision: 10 } }
    ]);
    await state(page, "cancelled");
    await expect(page.locator(".operation-follow")).toContainText("cancelled");
    await expect(page.getByRole("button", { name: "Cancel operation", exact: true })).toBeDisabled();
});

test("file restore survives a progress read failure and opens the registered project", async ({ page }) => {
    await open(page, "/projects", "h3-read-error-until=2");
    const dialog = await chooseRestoreZip(page);
    await dialog.getByRole("button", { name: "Restore project", exact: true }).click();
    await expect(dialog.locator(".operation-follow")).toContainText("temporarily unavailable");
    await dialog.getByRole("button", { name: "Retry", exact: true }).click();
    await expect.poll(async () => (await requests(page, "operations.get")).length).toBe(2);
    await dialog.getByRole("button", { name: "Retry", exact: true }).click();
    await expect(dialog.locator(".operation-follow")).toContainText("running");
    expect(await requests(page, "backups.restore")).toEqual([{
        method: "backups.restore", params: { archivePath: "C:/Outside/Unity Project.zip", destinationDirectory: "C:\\Fixture\\H3 Restored", idempotencyKey: expect.any(String) }
    }]);
    await state(page, "succeeded");
    await expect(dialog.getByRole("status")).toContainText("succeeded");
    await dialog.getByRole("button", { name: "Open project", exact: true }).click();
    await expect(page).toHaveURL(new RegExp("/projects/" + restoredProjectId + "$"));
    expect((await requests(page, "operations.get")).every((request) => request.params.operationId === operationId)).toBe(true);
});

test("a failed reconnect keeps the original restore request and idempotency key", async ({ page }) => {
    await open(page, "/projects", "h3-restore-unknown=1");
    const dialog = await chooseRestoreZip(page);
    await dialog.getByRole("button", { name: "Restore project", exact: true }).click();
    await expect(dialog.getByRole("alert")).toContainText("result of this request is unknown");
    await expect(dialog.getByLabel("Parent directory", { exact: true })).toBeDisabled();
    await dialog.getByRole("button", { name: "Retry", exact: true }).click();
    await expect(dialog.getByRole("alert")).toContainText("result of this request is unknown");
    await expect(dialog.getByLabel("Parent directory", { exact: true })).toBeDisabled();
    await dialog.getByRole("button", { name: "Retry", exact: true }).click();
    await expect(dialog.locator(".operation-follow")).toContainText("running");
    const attempts = await requests(page, "backups.restore");
    expect(attempts).toEqual([attempts[0], attempts[0], attempts[0]]);
});

test("an unknown backup creation does not start a second task or label closing as cancellation", async ({ page }) => {
    await open(page, "/projects", "h3-backup-create-error=write_outcome_unknown");
    await page.getByRole("button", { name: "Backups", exact: true }).first().click();
    const dialog = page.locator("md-dialog[open]");
    await dialog.getByRole("textbox", { name: "File name", exact: true }).fill("Archive.ZIP");
    await dialog.getByRole("button", { name: "Create backup", exact: true }).click();
    await expect(dialog.getByRole("alert")).toContainText("result of this request is unknown");
    await expect(dialog.getByRole("button", { name: "Retry", exact: true })).toBeEnabled();
    await expect(dialog.getByRole("button", { name: "Cancel", exact: true })).toHaveCount(0);
    expect(await requests(page, "backups.create")).toEqual([{
        method: "backups.create",
        params: { projectId, expectedRevision: 2, compressionMode: "fast", excludeVpmPackages: false, includeLibrary: false,
            destinationFile: "C:\\Fixture\\Backups\\Archive.ZIP", idempotencyKey: expect.any(String) }
    }]);
    await dialog.getByRole("button", { name: "Close", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    expect(await requests(page, "operations.cancel")).toEqual([]);
});

test("Settings Unity errors stay with the action and a corrected registration succeeds without a popup", async ({ page }) => {
    await open(page, "/settings", "h3-unity-register-error=1");
    await selectSettingsSection(page, "associations");
    const host = page.getByRole("region", {name:"Unity installations",exact:true});
    const choose = host.getByRole("button", {name:"Manually select",exact:true});
    await choose.click();
    await expectRequestError(host.getByRole("alert"), "unity_installation_invalid");
    const before = await choose.boundingBox();
    await choose.click();
    await expect(host.getByRole("alert")).toHaveCount(0);
    await expect(choose).toBeEnabled();
    await expect(page.locator("md-dialog[open]")).toHaveCount(0);
    await expect.poll(() => host.locator(".reminder").count()).toBe(0);
    await expect(page.locator(".reminder-floating")).toHaveCount(0);
    const after = await choose.boundingBox();
    expect(after!.y).toBeCloseTo(before!.y, 0);
    expect(await requests(page, "unity.installations.register")).toHaveLength(2);
});

test("Unity launch outcomes keep the project row unchanged and never add a prompt", async ({ page }) => {
    for (const [query, reachesLaunch] of [["", true], ["&unityLaunchError=unity_project_running", true], ["&unityOptionsError=1", false]] as const) {
        await page.goto(`/browser-harness.html?route=/projects&state=unity-automatic${query}`);
        const row = page.locator(".project-row-actions").first().locator("xpath=ancestor::tr");
        const launch = row.getByRole("button", { name: "Open Unity", exact: true });
        await expect(launch).toBeEnabled();
        const before = await row.boundingBox();
        await launch.click();
        await expect.poll(() => page.evaluate(() => window.unityRequests.length)).toBe(reachesLaunch ? 2 : 1);
        await expect(launch).toBeEnabled();
        expect((await row.boundingBox())!.height).toBe(before!.height);
        await expect(row.getByRole("status")).toHaveCount(0);
        await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
        await expect(page.locator("md-dialog[open]")).toHaveCount(0);
        expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch").length)).toBe(reachesLaunch ? 1 : 0);
    }
});

for (const route of ["/projects", `/projects/${projectId}/packages`]) {
    test(`Unity launch keeps its result without adding a status menu or dialog in ${route}`, async ({ page }) => {
        await page.goto(`/browser-harness.html?route=${encodeURIComponent(route)}&state=unity-automatic`);
        const controls = route === "/projects" ? page.locator(".project-row-actions").first() : page.getByRole("navigation", { name: "Project actions" });
        const more = controls.getByRole("button", { name: /^More actions for/ });
        await menuTransition(controls.locator('md-menu[data-menu-kind="actions"]'), "opened", () => more.click());
        await expect(page.getByRole("menuitem", { name: "Unity launch status", exact: true })).toHaveCount(0);
        await menuTransition(controls.locator('md-menu[data-menu-kind="actions"]'), "closed", () => page.keyboard.press("Escape"));
        await controls.getByRole("button", { name: "Open Unity", exact: true }).click();
        await expect.poll(() => page.evaluate(() => window.unityRequests.some((r) => r.method === "unity.launch"))).toBe(true);
        expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launchStatus"))).toEqual([]);
        await menuTransition(controls.locator('md-menu[data-menu-kind="actions"]'), "opened", () => more.click());
        await expect(page.getByRole("menuitem", { name: "Unity launch status", exact: true })).toHaveCount(0);
        await expect(page.getByRole("menuitem", { name: "Open Project Directory", exact: true })).toBeVisible();
        await expect(page.locator("md-dialog[open]")).toHaveCount(0);
        expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launchStatus"))).toEqual([]);
        expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch"))).toHaveLength(1);
        await menuTransition(controls.locator('md-menu[data-menu-kind="actions"]'), "closed", () => page.keyboard.press("Escape"));
        await expect(more).toBeFocused();
    });
}

async function open(page: Page, route: string, params = "") {
    await page.goto(`/browser-harness.html?route=${encodeURIComponent(route)}&h3=1&${params}`);
}

async function requests(page: Page, method: string) {
    return page.evaluate((method) => window.h3Requests.filter((request) => request.method === method), method);
}

test("an old closed event cannot close an action menu that has already reopened", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&state=unity-automatic");
    const controls = page.locator(".project-row-actions").first();
    const more = controls.getByRole("button", { name: /^More actions for/ });
    const menu = controls.locator("md-menu");
    await menuTransition(menu, "opened", () => more.click());
    await menuTransition(menu, "closed", () => page.keyboard.press("Escape"));
    await menuTransition(menu, "opened", () => more.click());
    await expect(page.getByRole("menuitem", { name: "Open Project Directory", exact: true })).toBeVisible();
    await controls.locator("md-menu").evaluate(async (element) => {
        element.dispatchEvent(new Event("closed"));
        await new Promise((resolve) => requestAnimationFrame(resolve));
    });
    await expect(page.getByRole("menuitem", { name: "Open Project Directory", exact: true })).toBeVisible();
    await menuTransition(menu, "closed", () => page.keyboard.press("Escape"));
    await expect(page.getByRole("menuitem", { name: "Open Project Directory", exact: true })).toBeHidden();
    await expect(more).toBeFocused();
});

async function menuTransition(menu: Locator, event: "opened" | "closed", action: () => Promise<void>) {
    const pending = await menu.page().locator("body").evaluateHandle((element, name) => ({ done: new Promise<void>((resolve) => {
        const listener = (current: Event) => {
            if (!(current.target instanceof Element) || !current.target.matches('md-menu[data-menu-kind="actions"]')) return;
            element.removeEventListener(name, listener, true);
            resolve();
        };
        element.addEventListener(name, listener, true);
    }) }), event);
    try { await action(); await pending.evaluate(({ done }) => done); }
    finally { await pending.dispose(); }
}

async function state(page: Page, state: string) {
    await page.evaluate((state) => { window.h3Operation = { ...window.h3Operation, state, revision: window.h3Operation.revision + 1 }; }, state);
}

async function chooseRestoreZip(page: Page) {
    await selectRestoreBackup(page);
    await expect(page.getByRole("dialog", { name: "Restore project", exact: true })).toBeVisible();
    const dialog = page.locator("md-dialog[open]");
    await dialog.getByLabel("Project name", { exact: true }).fill("H3 Restored");
    return dialog;
}
