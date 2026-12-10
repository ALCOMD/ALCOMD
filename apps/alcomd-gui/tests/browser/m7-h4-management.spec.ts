import { openLocalExtensionInstall } from "./extension-install-entry";
import { confirmPermissionChange } from "./permission-switch-actions";
import { expectRequestError } from "./request-error-assertions";
import { requestErrorMessage } from "../../src/request-errors";
import { displayPath } from "../../src/display-path";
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
    await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
    await expect(modal(page).getByRole("heading", { name: "Required permissions", exact: true })).toBeVisible();
    const requested = modal(page).getByRole("region", { name: "Requested permissions", exact: true });
    await expect(requested.getByText("Read projects", { exact: true })).toBeVisible();
    await expect(requested.getByText("Run in background", { exact: true })).toHaveCount(0);
    await expect(modal(page).getByRole("region", { name: "Allowed permissions", exact: true })).toHaveCount(0);
}
async function uninstallReview(page: Page, deleteData = false) {
    await page.getByRole("button", { name: "Uninstall extension", exact: true }).click();
    const removal = modal(page).getByLabel("Delete extension-owned data during uninstall", { exact: true });
    await expect(removal).not.toBeChecked();
    if (deleteData) await removal.check();
    await modal(page).getByRole("button", { name: "Create uninstall plan", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Review extension uninstall", exact: true })).toBeVisible();
}

test("H4 extension pagination keeps loaded cards on failure and retries the same opaque cursor", async ({ page }) => {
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
    expect((await requests(page, "extensions.planInstall"))[0]!.params).toEqual({ packagePath, expectedRevision: 0 });
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    await modal(page).getByRole("button", { name: "Decline", exact: true }).click();
    await expect(modal(page).getByLabel("Extension package", { exact: true })).toHaveValue(displayPath(packagePath));
    await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
    await modal(page).getByRole("button", { name: "Agree and install", exact: true }).click();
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

test("H4 install retries an unknown Apply with the original consent and key and follows the accepted operation", async ({ page }) => {
    await open(page);
    await installReview(page);
    await page.evaluate(() => window.h4Management.failNext("extensions.applyInstall", "write_outcome_unknown"));
    await modal(page).getByRole("button", { name: "Agree and install", exact: true }).click();
    await expect(modal(page).getByRole("alert")).toContainText("The result of this request is unknown");
    await expect(modal(page).getByRole("button", { name: "Agree and install", exact: true })).toBeDisabled();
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

test("H4 quarantined extension recovery uses explicit enable and preserves a refusal without granting permissions", async ({ page }) => {
    await open(page, true, "&h4-quarantined=1");
    await expect(page.getByRole("button", { name: "Open Portable UI", exact: true })).toBeDisabled();
    await expect(page.getByText("Quarantine", { exact: true }).locator("..")).toContainText("quarantined");
    await page.evaluate(() => window.h4Management.failNext("extensions.enable", "extension_package_untrusted"));
    await page.getByRole("button", { name: "Recover extension", exact: true }).click();
    await expect.poll(() => requests(page, "extensions.enable").then((items) => items.length)).toBe(1);
    await expect(page.getByRole("button", { name: "Recover extension", exact: true })).toBeEnabled();
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Open Portable UI", exact: true })).toBeDisabled();
    await page.getByRole("button", { name: "Recover extension", exact: true }).click();
    await expect(page.getByRole("button", { name: "Recover extension", exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Open Portable UI", exact: true })).toBeEnabled();
    await expect(page.getByRole("alert")).toHaveCount(0);
    expect(await requests(page, "extensions.enable")).toHaveLength(2);
    expect(await requests(page, "extensions.setGrant")).toHaveLength(0);
    expect(await requests(page, "extensions.revokeGrant")).toHaveLength(0);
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

async function openPermissions(page: Page) {
    await page.getByRole("button", { name: "Manage permissions", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Extension permissions", exact: true })).toBeVisible();
}
const permissions = (page: Page) => modal(page).locator(".extension-permission-options");
const permission = (page: Page, name: string) => modal(page).getByRole("group", { name, exact: true });
const background = (page: Page) => permission(page, "Run in background");
const projects = (page: Page) => permission(page, "Read projects");

test("H4 permission declarations remain separate from empty and partial actual grants", async ({ page }) => {
    await open(page, true);
    await page.evaluate((extensionId) => window.h4Management.setGrants(extensionId, []), H4_ALPHA);
    await openPermissions(page);
    await expect(projects(page).getByRole("heading", { name: "Read projects", exact: true })).toBeVisible();
    await expect(background(page).getByRole("heading", { name: "Run in background", exact: true })).toBeVisible();
    await expect(modal(page).getByRole("region", { name: "Required permissions", exact: true }).getByRole("group", { name: "Read projects", exact: true })).toBeVisible();
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).not.toBeChecked();
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).not.toBeChecked();
    await expect(projects(page).getByRole("combobox")).toHaveCount(0);
    await page.evaluate((extensionId) => window.h4Management.setGrants(extensionId, [{ permission: "background.run", resourceKind: "Extension", resourceId: extensionId }]), H4_ALPHA);
    await modal(page).getByRole("button", { name: "Refresh", exact: true }).click();
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).toBeChecked();
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).toBeEnabled();
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).not.toBeChecked();
    await expect(projects(page).getByRole("combobox")).toHaveCount(0);
    expect(await requests(page, "extensions.setGrant")).toHaveLength(0);
});

test("H4 project-read permission is one capability switch and never enumerates project identities", async ({ page }) => {
    await open(page, true, "&windows-paths=1");
    await page.evaluate((id) => window.h4Management.setGrants(id, []), H4_ALPHA);
    await openPermissions(page);
    const toggle = projects(page).getByRole("switch", { name: "Read projects", exact: true });
    await expect(toggle).not.toBeChecked();
    await expect(projects(page)).toContainText("View basic information about all current and future projects.");
    await expect(modal(page).getByRole("combobox")).toHaveCount(0);
    expect(await requests(page, "extensions.setGrant")).toHaveLength(0);
    await confirmPermissionChange(page, "extensions.setGrant", () => toggle.click());
    await expect(toggle).toBeChecked();
    expect((await requests(page, "extensions.setGrant"))[0]!.params).toEqual({ extensionId: H4_ALPHA, permission: "projects.read", resourceKind: "Global", resourceId: "*", expectedGrantRevision: 4 });
    await confirmPermissionChange(page, "extensions.revokeGrant", () => toggle.click());
    await expect(toggle).not.toBeChecked();
    expect((await requests(page, "extensions.revokeGrant"))[0]!.params).toEqual({ extensionId: H4_ALPHA, permission: "projects.read", resourceKind: "Global", resourceId: "*", expectedGrantRevision: 5 });
    expect(await requests(page, "projects.list")).toHaveLength(0);
    expect(await requests(page, "extensions.enable")).toHaveLength(0);
});

test("H4 permission read failure stays visible until an explicit refresh and never becomes a false empty grant list", async ({ page }) => {
    await open(page, true);
    await page.evaluate(() => window.h4Management.hold("extensions.permissions.list", true));
    await openPermissions(page);
    await expect.poll(() => page.evaluate(() => window.h4Management.pending.filter((request) => request.method === "extensions.permissions.list").length)).toBeGreaterThan(0);
    await page.evaluate(() => {
        window.h4Management.hold("extensions.permissions.list", false);
        while (window.h4Management.release("extensions.permissions.list", "store_unavailable")) { /* Drain only initial held reads. */ }
    });
    await expectRequestError(modal(page).getByRole("alert"), "store_unavailable");
    await expect(permissions(page)).toHaveCount(0);
    await expect(modal(page).getByText("Not allowed", { exact: true })).toHaveCount(0);
    await modal(page).getByRole("alert").getByRole("button", { name: "Refresh", exact: true }).click();
    await expect(modal(page).getByRole("alert")).toHaveCount(0);
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).toBeChecked();
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).toBeChecked();
    expect(await requests(page, "extensions.setGrant")).toHaveLength(0);
    expect(await requests(page, "extensions.revokeGrant")).toHaveLength(0);
    await page.evaluate(() => window.h4Management.failNext("extensions.revokeGrant", "write_outcome_unknown"));
    await background(page).getByRole("switch", { name: "Run in background", exact: true }).click();
    await expect(modal(page).getByRole("alert")).toContainText("The permission change may have completed.");
    await expect(permissions(page)).toHaveCount(0);
    await expect(modal(page).getByRole("button", { name: /^Revoke / })).toHaveCount(0);
    await expect(modal(page).getByRole("switch")).toHaveCount(0);
    expect(await requests(page, "extensions.revokeGrant")).toHaveLength(1);
    await modal(page).getByRole("alert").getByRole("button", { name: "Refresh", exact: true }).click();
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).toBeChecked();
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).toBeChecked();
    await expect(modal(page).getByRole("alert")).toHaveCount(0);
    expect(await requests(page, "extensions.revokeGrant")).toHaveLength(1);
});

test("H4 grant pagination rejects a changed revision without mixing old scopes and refreshes before revoking", async ({ page }) => {
    await open(page, true);
    await page.evaluate(() => {
        window.coreEvents.hold(true);
        window.h4Management.hold("extensions.permissions.list", true);
    });
    await openPermissions(page);
    await expect.poll(() => page.evaluate(() => window.h4Management.pending.filter((request) => request.method === "extensions.permissions.list").length)).toBeGreaterThan(0);
    // The first page is frozen at revision 3; change authority before the next cursor is queried.
    await page.evaluate((extensionId) => {
        window.h4Management.setGrants(extensionId, [{ permission: "background.run", resourceKind: "Extension", resourceId: extensionId }]);
        window.h4Management.hold("extensions.permissions.list", false);
        while (window.h4Management.release("extensions.permissions.list")) { /* Deliver only already-frozen pages. */ }
    }, H4_ALPHA);
    await expectRequestError(modal(page).getByRole("alert"), "revision_conflict");
    await expect(permissions(page)).toHaveCount(0);
    await expect(modal(page).locator(".extension-grants li")).toHaveCount(0);
    await page.evaluate(() => window.coreEvents.hold(false));
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).toBeChecked();
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).not.toBeChecked();
    await confirmPermissionChange(page, "extensions.revokeGrant", () => background(page).getByRole("switch", { name: "Run in background", exact: true }).click());
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).not.toBeChecked();
    expect((await requests(page, "extensions.revokeGrant"))[0]!.params).toMatchObject({ permission: "background.run", resourceKind: "Extension", resourceId: H4_ALPHA, expectedGrantRevision: 4 });
    expect((await requests(page, "extensions.permissions.list")).some((request) => request.params.cursor === `${H4_ALPHA}:3:1`)).toBe(true);
});

test("H4 late permission reads cannot overwrite a reopened dialog or its newer explicit refresh", async ({ page }) => {
    await open(page, true);
    await page.evaluate(() => window.h4Management.hold("extensions.permissions.list", true));
    await openPermissions(page);
    await expect.poll(() => page.evaluate(() => window.h4Management.pending.filter((request) => request.method === "extensions.permissions.list").length)).toBeGreaterThan(0);
    await modal(page).getByRole("button", { name: "Close", exact: true }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.evaluate((extensionId) => {
        window.h4Management.setGrants(extensionId, [{ permission: "projects.read", resourceKind: "Global", resourceId: "*" }]);
        window.h4Management.hold("extensions.permissions.list", false);
    }, H4_ALPHA);
    await openPermissions(page);
    await expect(permissions(page)).toHaveCount(0);
    expect(await page.evaluate(() => window.h4Management.pending.filter((request) => request.method === "extensions.permissions.list").length)).toBe(1);
    await page.evaluate(() => window.h4Management.release("extensions.permissions.list"));
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).toBeChecked();
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).not.toBeChecked();
    await page.evaluate((extensionId) => window.h4Management.setGrants(extensionId, []), H4_ALPHA);
    await modal(page).getByRole("button", { name: "Refresh", exact: true }).click();
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).not.toBeChecked();
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).not.toBeChecked();
    await page.evaluate(async () => {
        while (window.h4Management.release("extensions.permissions.list")) { /* Late old dialog reads must not publish. */ }
        await new Promise<void>((resolve) => window.requestAnimationFrame(() => window.requestAnimationFrame(() => resolve())));
    });
    await expect(background(page).getByRole("switch", { name: "Run in background", exact: true })).not.toBeChecked();
    await expect(projects(page).getByRole("switch", { name: "Read projects", exact: true })).not.toBeChecked();
    await expect(projects(page).getByRole("combobox")).toHaveCount(0);
    await expect(modal(page).getByRole("alert")).toHaveCount(0);
});

test("H4 project permission does not depend on loading a project list", async ({ page }) => {
    await open(page, true);
    await page.evaluate(() => window.h4Management.failNext("projects.list", "store_unavailable"));
    await openPermissions(page);
    const toggle = projects(page).getByRole("switch", { name: "Read projects", exact: true });
    await expect(toggle).toBeChecked();
    await confirmPermissionChange(page, "extensions.revokeGrant", () => toggle.click());
    await expect(toggle).not.toBeChecked();
    await expect(modal(page).getByRole("alert")).toHaveCount(0);
    expect(await requests(page, "projects.list")).toHaveLength(0);
    expect((await requests(page, "extensions.revokeGrant"))[0]!.params).toMatchObject({permission:"projects.read",resourceKind:"Global",resourceId:"*"});
});


test("Install confirms signed terms before required permissions and sends one frozen consent", async ({ page }) => {
    await open(page, false, "&h4-terms=1&h4-long-terms=1");
    await openLocalExtensionInstall(page);
    await modal(page).getByLabel("Extension package", { exact: true }).fill(packagePath);
    await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
    await expect(modal(page).getByRole("heading", { name: "Extension terms", exact: true })).toBeVisible();
    const terms = modal(page).locator(".extension-install-terms-text");
    await expect(terms).toContainText("Use this extension only with disposable test data.");
    expect(await terms.evaluate((element) => element.scrollHeight > element.clientHeight)).toBe(true);
    expect(await terms.evaluate((element) => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    await modal(page).getByRole("button", { name: "Agree and continue", exact: true }).click();
    await expect(modal(page).getByRole("heading", { name: "Required permissions", exact: true })).toBeVisible();
    await expect(modal(page).getByText("Read projects", { exact: true })).toBeVisible();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    await modal(page).getByRole("button", { name: "Agree and install", exact: true }).click();
    await expect.poll(async () => (await requests(page, "extensions.applyInstall")).length).toBe(1);
    expect((await requests(page, "extensions.applyInstall"))[0]!.params.consent).toEqual({ planFingerprint: "a".repeat(64), installationTermsAccepted: true, requiredPermissionsAccepted: true });
    expect(await requests(page, "extensions.setGrant")).toHaveLength(0);
});

for (const stage of ["terms", "permissions"] as const) {
    test(`Declining installation ${stage} makes no install or permission write`, async ({ page }) => {
        await open(page, false, "&h4-terms=1");
        await openLocalExtensionInstall(page);
        await modal(page).getByLabel("Extension package", { exact: true }).fill(packagePath);
        await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
        if (stage === "permissions") await modal(page).getByRole("button", { name: "Agree and continue", exact: true }).click();
        await modal(page).getByRole("button", { name: "Decline", exact: true }).click();
        await expect(modal(page).getByRole("status")).toContainText("Installation not completed:");
        expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
        expect(await requests(page, "extensions.setGrant")).toHaveLength(0);
        await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
        await expect(modal(page).getByRole("heading", { name: "Extension terms", exact: true })).toBeVisible();
        expect(await requests(page, "extensions.planInstall")).toHaveLength(2);
    });
}

for (const hasTerms of [false, true]) {
    test(`Installation skips empty required permissions with terms=${hasTerms}`, async ({ page }) => {
        await open(page, false, "&h4-no-required=1" + (hasTerms ? "&h4-terms=1" : ""));
        await openLocalExtensionInstall(page);
        await modal(page).getByLabel("Extension package", { exact: true }).fill(packagePath);
        await modal(page).getByRole("button", { name: "Install extension", exact: true }).click();
        if (hasTerms) await modal(page).getByRole("button", { name: "Agree and install", exact: true }).click();
        await expect.poll(async () => (await requests(page, "extensions.applyInstall")).length).toBe(1);
        expect((await requests(page, "extensions.applyInstall"))[0]!.params.consent).toEqual({ planFingerprint: "a".repeat(64), installationTermsAccepted: hasTerms, requiredPermissionsAccepted: false });
        expect(await requests(page, "extensions.setGrant")).toHaveLength(0);
    });
}

test("Permission management separates required optional and other permissions and grants an undeclared capability", async ({ page }) => {
    await open(page, true);
    await openPermissions(page);
    const required = modal(page).getByRole("region", { name: "Required permissions", exact: true });
    const optional = modal(page).getByRole("region", { name: "Optional permissions", exact: true });
    const other = modal(page).getByRole("region", { name: "Other permissions", exact: true });
    await expect(modal(page).locator(".extension-permission-group > h3")).toHaveText(["Required permissions", "Optional permissions", "Other permissions"]);
    await expect(required.getByRole("switch")).toHaveCount(1);
    await expect(required.getByRole("switch", { name: "Read projects", exact: true })).toBeVisible();
    await expect(optional.getByRole("switch")).toHaveCount(1);
    await expect(optional.getByRole("switch", { name: "Run in background", exact: true })).toBeVisible();
    await expect(other.getByRole("switch")).toHaveCount(10);
    await expect(other.getByRole("switch", { name: "Read MCP subscription streams", exact: true })).toBeVisible();
    await expect(modal(page).getByRole("switch")).toHaveCount(12);
    const toggle = other.getByRole("switch", { name: "Read MCP Core connections", exact: true });
    await expect(toggle).not.toBeChecked();
    await toggle.click();
    await expect(toggle).toBeChecked();
    expect((await requests(page, "extensions.setGrant"))[0]!.params).toMatchObject({ permission: "mcp.connections.read", resourceKind: "Global", resourceId: "*" });
    await toggle.click();
    await expect(toggle).not.toBeChecked();
});
