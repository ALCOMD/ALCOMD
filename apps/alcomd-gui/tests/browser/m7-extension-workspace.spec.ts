import { openLocalExtensionInstall } from "./extension-install-entry";
import { H4_ADDED, H4_ALPHA } from "./h4-management-client";
import { expect, test } from "@playwright/test";
import { createTranslator } from "../../src/i18n";

test.use({ viewport: { width: 1440, height: 900 } });

test("The empty extension list keeps local installation reachable", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fextensions&state=empty");
    await expect(page.getByRole("heading", { name: "No extensions installed", exact: true })).toBeVisible();
    await expect(page.getByRole("article")).toHaveCount(0);
    await openLocalExtensionInstall(page);
    await expect(page.getByRole("dialog", { name: "Install extension", exact: true })).toBeVisible();
});

test("Extensions expose installed rows and their lifecycle and Open actions", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fextensions&state=ready&h4-management=1");
    await expect(page.getByRole("heading", { name: "Installed extensions", exact: true })).toBeVisible();
    const card = page.getByRole("article", { name: "com.example.alpha", exact: true });
    await expect(card.getByRole("heading", { name: "com.example.alpha", exact: true })).toBeVisible();
    await expect(card.getByText("Running", { exact: true })).toBeVisible();
    await expect(page.getByRole("table", { name: "Extensions", exact: true })).toHaveCount(0);
    await card.getByRole("switch", { name: "Enabled", exact: true }).click();
    await expect(card.getByRole("switch", { name: "Enabled", exact: true })).not.toBeChecked();
    await expect(card.getByText("Disabled", { exact: true })).toBeVisible();
    await expect(card.getByRole("button", { name: "Open", exact: true })).toBeDisabled();
    await card.getByRole("button", { name: "Manage extension", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Extension detail", exact: true })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Details", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "Enable", exact: true })).toBeEnabled();
});

test("Installed extension cards and details localize publisher text while showing the stable ID", async ({ page }) => {
    for (const { locale, name, description } of [
        { locale: "en-US", name: "Alpha extension", description: "Original Alpha description" },
        { locale: "zh-CN", name: "Alpha 扩展", description: "Alpha 扩展简介" }
    ] as const) {
        await page.goto(`/browser-harness.html?route=%2Fextensions&state=ready&h4-management=1&extension-localized-display&locale=${locale}`);
        const t = createTranslator(locale);
        const card = page.getByRole("article", { name: H4_ALPHA, exact: true });
        await expect(card.getByRole("heading", { name, exact: true })).toHaveAttribute("lang", "");
        await expect(card.getByText(description, { exact: true })).toBeVisible();
        await expect(card.getByText(H4_ALPHA, { exact: true })).toBeVisible();
        await card.getByRole("button", { name: t("Manage extension"), exact: true }).click();
        await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
        await expect(page.getByText(description, { exact: true })).toHaveAttribute("lang", "");
        await expect(page.getByRole("code").filter({ hasText: H4_ALPHA })).toBeVisible();
        await expect(page.getByRole("button", { name: t("Uninstall extension"), exact: true })).toBeVisible();
    }
});

test("Extension management dialogs and embedded pages show localized names with stable IDs", async ({ page }) => {
    const t = createTranslator("zh-CN");
    const name = "Alpha 扩展";
    await page.goto(`/browser-harness.html?route=${encodeURIComponent(`/extensions/${H4_ALPHA}`)}&state=ready&h4-management=1&extension-localized-display&locale=zh-CN`);
    const dialog = page.locator("md-dialog[open]");
    await page.getByRole("button", { name: t("Uninstall extension"), exact: true }).click();
    await expect(dialog.getByText(name, { exact: true })).toBeVisible();
    await dialog.getByRole("button", { name: t("Create uninstall plan"), exact: true }).click();
    await expect(dialog.getByRole("heading", { name: t("Review extension uninstall"), exact: true })).toBeVisible();
    await expect(dialog.getByText(name, { exact: true })).toHaveAttribute("lang", "");
    await expect(dialog.getByRole("code").filter({ hasText: H4_ALPHA })).toBeVisible();
    await dialog.getByRole("button", { name: t("Discard plan"), exact: true }).click();
    await expect(dialog).toHaveCount(0);

    await page.getByRole("button", { name: "Workspace", exact: true }).click();
    await expect(page.locator(".extension-chrome").getByText(name)).toHaveAttribute("lang", "");
    await expect(page.locator(".extension-chrome").getByRole("code")).toHaveText(H4_ALPHA);
    await expect(page.locator(".extension-page")).toBeVisible();
});

test("Extensions open only their declared embedded pages through the installed list", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fextensions&state=ready");
    await page.getByRole("article", { name: "com.vrclearn.discord", exact: true }).getByRole("button", { name: "Open", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Workspace", exact: true })).toBeVisible();
});

test("Enabling an installed extension acts immediately on its current revision", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fextensions&state=ready&h4-management=1&h4-disabled");
    const enabled = page.getByRole("article", { name: H4_ALPHA, exact: true }).getByRole("switch", { name: "Enabled", exact: true });
    await expect(enabled).not.toBeChecked();
    await enabled.click();
    await expect(enabled).toBeChecked();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await page.evaluate(() => window.h4Management.requests.filter((item) => item.method === "extensions.enable").map((item) => item.params))).toEqual([{ extensionId: H4_ALPHA, expectedRevision: 4 }]);
});

test("Extension install review shares its input modal and closing leaves a pending request without applying", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fextensions&state=ready&h4-management=1");
    await openLocalExtensionInstall(page);
    await expect(page.getByRole("dialog", { name: "Install extension", exact: true })).toBeVisible();
    // Material's named native dialog owns the slotted light-DOM form.
    const dialog = page.locator("md-dialog[open]");
    const packagePath = "C:\\Fixture\\extension.alcomdextension";
    await dialog.getByLabel("Extension package", { exact: true }).fill(packagePath);
    await expect(dialog.getByLabel("Expected registry revision", { exact: true })).toHaveCount(0);
    await dialog.getByRole("button", { name: "Preview extension", exact: true }).click();
    await expect(page.getByRole("dialog")).toHaveCount(1);
    await expect(dialog.getByText("Archive SHA-256", { exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.h4Management.requests.filter((r) => r.method === "extensions.applyInstall"))).toHaveLength(0);
    await dialog.getByRole("button", { name: "Close", exact: true }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const requests = await page.evaluate(() => window.h4Management.requests);
    expect(requests.filter((r) => r.method === "extensions.planInstall").map((r) => r.params)).toEqual([{ packagePath, expectedRevision: 0, enable: false }]);
    expect(requests.filter((r) => r.method === "extensions.applyInstall")).toHaveLength(0);
});

test("Extension uninstall opens a named modal with cancel", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fextensions%2Fcom.vrclearn.discord&state=ready");
    await page.getByRole("button", { name: "Uninstall extension", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Uninstall extension", exact: true })).toBeVisible();
    const preparation = page.locator("md-dialog[open]").filter({ has: page.getByRole("heading", { name: "Uninstall extension", exact: true }) });
    await preparation.getByRole("button", { name: "Create uninstall plan", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Review extension uninstall", exact: true })).toBeVisible();
    const review = page.locator("md-dialog[open]").filter({ has: page.getByRole("heading", { name: "Review extension uninstall", exact: true }) });
    await expect(page.getByRole("dialog")).toHaveCount(1);
    await expect(review.getByText("retain data", { exact: true })).toBeVisible();
    await review.getByRole("button", { name: "Discard plan", exact: true }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
});
