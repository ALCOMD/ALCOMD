import { openLocalExtensionInstall } from "./extension-install-entry";
import { expectRequestError } from "./request-error-assertions";
import { requestErrorMessage } from "../../src/request-errors";
import { expect, test, type Page } from "@playwright/test";
import { H4_ADDED, H4_ALPHA, H4_BETA, H4_GAMMA } from "./h4-management-client";

test.use({ viewport: { width: 1440, height: 900 } });

const packagePath = "\\\\?\\C:\\Fixture\\長い拡張機能\\extension.alcomdextension";

async function open(page: Page, detail = false, extra = "") {
    const route = detail ? `/extensions/${H4_ALPHA}` : "/extensions";
    await page.goto(`/browser-harness.html?route=${encodeURIComponent(route)}&state=ready&h4-management=1${extra}`);
}
const modal = (page: Page) => page.locator("md-dialog[open]");
async function requests(page: Page, method: string) {
    return page.evaluate((name) => window.h4Management.requests.filter((request) => request.method === name), method);
}
async function installReview(page: Page) {
    await openLocalExtensionInstall(page);
    await modal(page).getByLabel("Extension package", { exact: true }).fill(packagePath);
    await expect(modal(page).getByLabel("Expected registry revision", { exact: true })).toHaveCount(0);
    await modal(page).getByRole("button", { name: "Preview extension", exact: true }).click();
    await expect(modal(page).getByText(H4_ADDED, { exact: true }).first()).toBeVisible();
    await expect(modal(page).getByText("Archive SHA-256", { exact: true })).toBeVisible();
    await expect(modal(page).getByText("windows-x86_64", { exact: true })).toBeVisible();
    await expect(modal(page).getByText(/same access as your user account/)).toBeVisible();
}
async function uninstallReview(page: Page, deleteData = false) {
    await page.getByRole("button", { name: "Uninstall extension", exact: true }).click();
    const removal = modal(page).getByLabel("Delete extension-owned data during uninstall", { exact: true });
    await expect(removal).not.toBeChecked();
    if (deleteData) await removal.check();
    await modal(page).getByRole("button", { name: "Create uninstall plan", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Review extension uninstall", exact: true })).toBeVisible();
}

test("H4 extension pagination keeps loaded rows on failure and retries the same opaque cursor", async ({ page }) => {
    await open(page);
    await expect(page.getByRole("article", { name: H4_ALPHA, exact: true })).toBeVisible();
    await expect(page.getByRole("article")).toHaveCount(1);
    await page.evaluate(() => window.h4Management.failNext("extensions.list", "daemon_unavailable"));
    await page.getByRole("button", { name: "Load more", exact: true }).click();
    await expect(page.getByRole("button", { name: "Retry loading more", exact: true })).toBeVisible();
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("article", { name: H4_ALPHA, exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Retry loading more", exact: true }).click();
    await expect(page.getByRole("article", { name: H4_BETA, exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Load more", exact: true }).click();
    await expect(page.getByRole("article", { name: H4_GAMMA, exact: true })).toBeVisible();
    await expect(page.getByRole("article")).toHaveCount(3);
    await expect(page.getByRole("button", { name: "Load more", exact: true })).toHaveCount(0);
    const paged = (await requests(page, "extensions.list")).filter((request) => request.params.cursor !== undefined);
    expect(paged.map((request) => request.params.cursor)).toEqual([`h4-after:${H4_ALPHA}`, `h4-after:${H4_ALPHA}`, `h4-after:${H4_BETA}`]);
});

test("H4 failed extension toggle retains its state and retries without changing page layout", async ({ page }) => {
    await open(page);
    const card = page.getByRole("article", { name: H4_ALPHA, exact: true });
    const toggle = card.getByRole("switch", { name: "Enabled", exact: true });
    await expect(toggle).toBeChecked();
    const before = await card.boundingBox();
    await page.evaluate(() => window.h4Management.failNext("extensions.disable", "permission_denied"));
    await toggle.click();
    await expect(toggle).toBeChecked();
    await expect(toggle).toBeFocused();
    await expect(toggle).toBeEnabled();
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    const failed = await card.boundingBox();
    expect(failed!.width).toBe(before!.width);
    expect(failed!.height).toBe(before!.height);
    await page.clock.install();
    await page.clock.fastForward(6000);
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await toggle.click();
    await expect(toggle).not.toBeChecked();
    await expect(card.getByRole("alert")).toHaveCount(0);
    await expect(toggle).toBeEnabled();
    await expect(card.locator(".reminder-floating")).toHaveCount(0);
    await page.clock.runFor(500);
    await expect(card).toBeVisible();
    const after = await card.boundingBox();
    expect(after!.y).toBe(before!.y);
    expect(after!.height).toBe(before!.height);
    expect(await requests(page, "extensions.disable")).toHaveLength(2);
});

test("H4 install preserves its raw path, reviews expected absence, and follows one accepted operation through completion", async ({ page }) => {
    await open(page);
    await installReview(page);
    expect((await requests(page, "extensions.planInstall"))[0]!.params).toEqual({ packagePath, expectedRevision: 0, enable: false });
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    await modal(page).getByRole("button", { name: "Close", exact: true }).click();
    await expect(modal(page)).toHaveCount(0);
    await installReview(page);
    await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
    await expect(modal(page).locator(".operation-follow")).toContainText(/running/i);
    await expect(page.getByRole("main").locator(".operation-follow")).toHaveCount(0);
    await expect(page.locator(".utility-workspace-toolbar").getByRole("button", { name: "Install extension", exact: true, includeHidden: true })).toBeDisabled();
    const operationId = await page.evaluate(() => window.h4Management.lastOperationId!);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await expect(modal(page).locator(".operation-follow")).toContainText(/succeeded/i);
    await modal(page).filter({ has: page.locator(".operation-follow") }).getByRole("button", { name: "Close", exact: true }).click();
    await expect(page.getByRole("article", { name: H4_ADDED, exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "Install extension", exact: true })).toBeEnabled();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(1);
    const reads = await requests(page, "operations.get");
    expect(reads.length).toBeGreaterThan(0);
    expect(reads.every((request) => request.params.operationId === operationId)).toBe(true);
});

test("H4 install retries an unknown Apply with the original decision and key and follows the accepted operation", async ({ page }) => {
    await open(page);
    await installReview(page);
    await page.evaluate(() => window.h4Management.failNext("extensions.applyInstall", "write_outcome_unknown"));
    await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
    await expect(modal(page).getByRole("alert")).toContainText("The result of this request is unknown");
    await expect(modal(page).getByRole("button", { name: "Install extension", exact: true })).toHaveCount(0);
    await expect(page.locator(".operation-follow")).toHaveCount(0);
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(1);
    const accepted = await page.evaluate(() => window.h4Management.lastOperationId);
    await modal(page).getByRole("button", { name: "Retry", exact: true }).click();
    await expect.poll(() => requests(page, "extensions.applyInstall").then((items) => items.length)).toBe(2);
    const [original, replay] = await requests(page, "extensions.applyInstall");
    expect(original!.params.idempotencyKey).toBe(original!.params.planId);
    expect(replay!.params).toEqual(original!.params);
    expect(await page.evaluate(() => window.h4Management.lastOperationId)).toBe(accepted);
    expect(await requests(page, "extensions.planInstall")).toHaveLength(1);
});

test("H4 quarantined extension recovery uses explicit enable and preserves a failure without toggling other extensions", async ({ page }) => {
    await open(page, true, "&h4-quarantined=1");
    await expect(page.getByRole("button", { name: "Workspace", exact: true })).toBeDisabled();
    await expect(page.getByText("Quarantine", { exact: true }).locator("..")).toContainText("quarantined");
    await page.evaluate(() => window.h4Management.failNext("extensions.enable", "extension_package_untrusted"));
    await page.getByRole("button", { name: "Recover extension", exact: true }).click();
    await expect.poll(() => requests(page, "extensions.enable").then((items) => items.length)).toBe(1);
    await expect(page.getByRole("button", { name: "Recover extension", exact: true })).toBeEnabled();
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Workspace", exact: true })).toBeDisabled();
    await page.getByRole("button", { name: "Recover extension", exact: true }).click();
    await expect(page.getByRole("button", { name: "Recover extension", exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Workspace", exact: true })).toBeEnabled();
    await expect(page.getByRole("alert")).toHaveCount(0);
    expect(await requests(page, "extensions.enable")).toHaveLength(2);
    expect((await requests(page, "extensions.enable")).every((item) => item.params.recover === true)).toBe(true);
});

test("H4 uninstall defaults to retaining data and keeps a failed delete-data operation and recovery error visible", async ({ page }) => {
    await open(page, true);
    await uninstallReview(page);
    expect((await requests(page, "extensions.planUninstall"))[0]!.params.dataDisposition).toBe("retain_data");
    await modal(page).getByRole("button", { name: "Discard plan", exact: true }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await uninstallReview(page, true);
    expect((await requests(page, "extensions.planUninstall"))[1]!.params.dataDisposition).toBe("delete_data");
    await modal(page).getByRole("button", { name: "Apply reviewed plan", exact: true }).click();
    await expect(modal(page).locator(".operation-follow")).toContainText(/running/i);
    await expect(page.getByRole("main").locator(".operation-follow")).toHaveCount(0);
    await expect(page.getByRole("main").getByRole("button", { name: "Uninstall extension", exact: true, includeHidden: true })).toBeDisabled();
    await page.evaluate(() => window.h4Management.complete("failed", "extension_recovery_required"));
    await expectRequestError(modal(page).getByRole("alert"), "extension_recovery_required");
    await expect(modal(page).locator(".operation-follow")).toContainText(/failed/i);
    await modal(page).getByRole("button", { name: "Close", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Extension detail", exact: true })).toBeVisible();
    expect(await requests(page, "extensions.applyUninstall")).toHaveLength(1);
    await expect(page.getByRole("main").getByRole("button", { name: "Uninstall extension", exact: true, includeHidden: true })).toBeDisabled();
});

test("H4 successful uninstall retains completion until the user opens the refreshed list", async ({ page }) => {
    await open(page, true);
    await uninstallReview(page);
    await modal(page).getByRole("button", { name: "Apply reviewed plan", exact: true }).click();
    await expect(page.locator(".operation-follow")).toContainText(/running/i);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await expect(page.getByText("Task completed.", { exact: true })).toBeVisible();
    await expect(page).toHaveURL(/\/extensions\//);
    await modal(page).getByRole("button", { name: "Extensions", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Extensions", exact: true })).toBeVisible();
    await expect(page.getByRole("article", { name: H4_BETA, exact: true })).toBeVisible();
    await expect(page.getByRole("article", { name: H4_ALPHA, exact: true })).toHaveCount(0);
    await expect(page.getByRole("alert")).toHaveCount(0);
    expect(await requests(page, "extensions.applyUninstall")).toHaveLength(1);
});

test("H4 late lifecycle completion does not leave a success notification on the next page", async ({ page }) => {
    await open(page);
    await page.evaluate(() => window.h4Management.hold("extensions.disable", true));
    await page.getByRole("article", { name: H4_ALPHA, exact: true }).getByRole("switch", { name: "Enabled", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.h4Management.pending.length)).toBe(1);
    await page.locator("#primary-navigation md-list-item").filter({ has: page.locator(".navigation-item-label", { hasText: /^Settings$/ }) }).click();
    await expect(page.getByRole("heading", { name: "Settings", exact: true })).toBeVisible();
    await page.evaluate(() => window.h4Management.release("extensions.disable"));
    await expect(page.getByRole("heading", { name: "Settings", exact: true })).toBeVisible();
    await expect(page.locator(".reminder-floating .reminder")).toHaveCount(0);
    await expect(page.locator(".reminder-floating")).toBeHidden();
    expect(await requests(page, "extensions.disable")).toHaveLength(1);
});
