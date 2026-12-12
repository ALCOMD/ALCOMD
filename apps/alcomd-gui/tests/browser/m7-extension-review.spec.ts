import { expect, test, type Page } from "@playwright/test";
import { createTranslator } from "../../src/i18n";
import { H4_ALPHA } from "./h4-management-client";
import { openLocalExtensionInstall } from "./extension-install-entry";

const app = "/browser-harness.html?state=ready&motion=reduced&h4-management=1&route=/extensions";
const dialog = (page: Page) => page.locator("md-dialog[open]");
const action = (page: Page, name: string) => dialog(page).getByRole("button", { name, exact: true });
const calls = (page: Page, method: string) => page.evaluate((key) => window.h4Management.requests.filter((request) => request.method === key).map((request) => request.params), method);
const path = "C:\\Fixture\\package.alcomdextension";
async function review(page: Page) {
    await openLocalExtensionInstall(page);
    await dialog(page).getByLabel("Extension package").fill(path);
    await expect(dialog(page).getByRole("checkbox", { name: "Enable after installation" })).not.toBeChecked();
    await dialog(page).getByRole("checkbox", { name: "Enable after installation" }).check();
    await action(page, "Preview extension").click();
    await expect(dialog(page).getByText("Archive SHA-256", { exact: true })).toBeVisible();
}

test("a single review covers terms, entries, source, digest and optional enablement", async ({ page }) => {
    await page.goto(app + "&h4-terms&h4-long-terms&m8-tool-provider");
    await review(page);
    await expect(dialog(page).getByRole("region", { name: "Changes in this update" })).toHaveCount(0);
    await expect(dialog(page).getByRole("region", { name: "Extension terms" })).toContainText("Fixture usage terms");
    await expect(dialog(page).getByRole("region", { name: "Declared CLI commands" })).toBeVisible();
    await expect(dialog(page).getByRole("region", { name: "Declared MCP tools" })).toBeVisible();
    await expect(dialog(page).getByText("Local file", { exact: true })).toBeVisible();
    expect(await calls(page, "extensions.planInstall")).toEqual([{ packagePath: path, expectedRevision: 0, enable: true }]);
    expect(await calls(page, "extensions.applyInstall")).toHaveLength(0);
    await action(page, "Install extension").click();
    await expect.poll(() => calls(page, "extensions.applyInstall")).toHaveLength(1);
    const [input] = await calls(page, "extensions.applyInstall");
    expect(input!.idempotencyKey).toBe(input!.planId);
    expect(await calls(page, "extensions.enable")).toHaveLength(0);
});

test("install submits once without opening the optional preview", async ({ page }) => {
    await page.goto(app);
    await openLocalExtensionInstall(page);
    await dialog(page).getByLabel("Extension package").fill(path);
    await action(page, "Install extension").click();
    await expect.poll(() => calls(page, "extensions.install")).toHaveLength(1);
    const [input] = await calls(page, "extensions.install");
    expect(input).toMatchObject({ packagePath: path, enable: false, idempotencyKey: expect.any(String) });
    expect(await calls(page, "extensions.applyInstall")).toHaveLength(0);
    expect(await calls(page, "extensions.planInstall")).toHaveLength(0);
});

test("direct update recovers the same request without a preview", async ({ page }) => {
    await page.goto(app + "/" + H4_ALPHA);
    await page.getByRole("button", { name: "Update from file" }).click();
    await dialog(page).getByLabel("Extension package").fill(path);
    await page.evaluate(() => window.h4Management.failNext("extensions.update", "write_outcome_unknown"));
    await action(page, "Update extension").click();
    await action(page, "Retry").click();
    await expect.poll(() => calls(page, "extensions.update")).toHaveLength(2);
    const [first, retry] = await calls(page, "extensions.update");
    expect(first).toMatchObject({ extensionId: H4_ALPHA, packagePath: path, idempotencyKey: expect.any(String) });
    expect(retry).toEqual(first);
    expect(await calls(page, "extensions.planUpdate")).toHaveLength(0);
    expect(await calls(page, "extensions.applyUpdate")).toHaveLength(0);
});

test("closing an optional preview leaves the package uninstalled", async ({ page }) => {
    await page.goto(app);
    await review(page);
    await action(page, "Close").click();
    await expect(dialog(page)).toHaveCount(0);
    expect(await calls(page, "extensions.applyInstall")).toHaveLength(0);
});

for (const online of [true, false]) {
    test(`manual update from ${online ? "the recorded URL" : "a file"} preserves activation, binds old and new digest, and retries with the original key`, async ({ page }) => {
        await page.goto(app + "/" + H4_ALPHA + "&update-source");
        await page.getByRole("button", { name: online ? "Check for updates" : "Update from file" }).click();
        if (online) {
            await action(page, "Continue").click();
            await expect(dialog(page).getByRole("heading", { name: "Updated example" })).toBeVisible();
            expect(await calls(page, "extensions.checkUpdate")).toEqual([{ extensionId: H4_ALPHA }]);
        } else await dialog(page).getByLabel("Extension package").fill(path);
        await expect(dialog(page).getByRole("checkbox", { name: "Enable after installation" })).toHaveCount(0);
        await dialog(page).locator("#extension-data").getByRole("combobox").click();
        await dialog(page).getByRole("option", { name: "Start fresh and keep a copy" }).click();
        await action(page, "Review update").click();
        const comparison = dialog(page).getByRole("table", { name: "Version comparison" });
        await expect(comparison.getByRole("row").nth(1).getByRole("cell")).toHaveText(["1.0.0", "1.1.0"]);
        const oldSource = "https://fixture.invalid/source.json";
        const source = comparison.getByRole("row").filter({ hasText: "Installation source" });
        await expect(source.getByRole("cell")).toHaveText([oldSource, online ? oldSource : "Local file"]);
        await expect(source.locator("strong")).toHaveCount(online ? 0 : 1);
        await expect(dialog(page).getByText("Added, removed or modified")).toHaveCount(0);
        await expect(dialog(page).getByText("Installed package SHA-256", { exact: true })).toBeVisible();
        await expect(dialog(page).getByText("b".repeat(64))).toBeVisible();
        await expect(dialog(page).getByText("Start fresh and keep a copy", { exact: true })).toBeVisible();
        expect(await calls(page, "extensions.planUpdate")).toEqual([{ extensionId: H4_ALPHA, expectedRevision: 4, dataChoice: "fresh",
            ...(online ? { url: "https://fixture.invalid/source.json", version: "1.1.0", expectedSourceFingerprint: "a".repeat(64) } : { packagePath: path }) }]);
        await page.evaluate(() => window.h4Management.failNext("extensions.applyUpdate", "write_outcome_unknown"));
        await action(page, "Update extension").click();
        await action(page, "Retry").click();
        await expect.poll(() => calls(page, "extensions.applyUpdate")).toHaveLength(2);
        const [first, second] = await calls(page, "extensions.applyUpdate");
        expect(first).toEqual(second);
        await page.evaluate(() => window.h4Management.complete("succeeded"));
        await expect(page.locator(".extension-facts").getByText("1.1.0", { exact: true }).first()).toBeVisible();
        await expect(page.getByRole("button", { name: "Disable", exact: true })).toBeVisible();
    });
}

for (const locale of ["en-US", "zh-CN", "ja-JP"] as const) {
    test(`resource to native update identifies changed entries alongside the new contents in ${locale}`, async ({ page }, testInfo) => {
        const t = createTranslator(locale);
        await page.setViewportSize({ width: locale === "en-US" ? 1000 : 480, height: 740 });
        await page.goto(app + "/" + H4_ALPHA + "&h4-resource-update&m8-tool-provider&locale=" + locale);
        await page.getByRole("button", { name: t("Update from file"), exact: true }).click();
        await dialog(page).getByLabel(t("Extension package")).fill(path);
        await action(page, t("Review update")).click();
        await expect(dialog(page).getByText(t("The new version runs native code with the same access as your user account. Update only if you trust its source."))).toBeVisible();
        const changes = dialog(page).getByRole("region", { name: t("Changes in this update") });
        const comparison = changes.getByRole("table", { name: t("Version comparison") });
        await expect(comparison.getByRole("columnheader")).toHaveText([t("Property"), t("Installed"), t("After update")]);
        await expect(comparison.getByRole("rowheader")).toHaveText([t("Version"), t("Author"), t("Run mode"), t("Installation source")]);
        await expect(comparison.getByRole("cell")).toHaveText([
            "1.0.0", "1.1.0", "Fixture Studio", "Fixture Labs", t("Resources only"), t("While Core runs"), t("Local file"), t("Local file")
        ]);
        await expect(comparison.locator("strong")).toHaveText(["1.1.0", "Fixture Labs", t("While Core runs")]);
        await expect(changes.getByRole("heading", { name: t("Added, removed or modified") })).toBeVisible();
        await expect(changes.locator("dt")).toHaveText([t("Page IDs"), t("CLI commands"), t("MCP tools"), t("Repository URLs"), t("Template keys")]);
        await expect(changes.getByRole("listitem")).toHaveText([
            "main", "tools", "echo", "apply", "echo", "apply", "https://old.invalid/source.json", "https://new.invalid/source.json", "avatar"
        ]);
        expect(await changes.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
        await expect(dialog(page).getByRole("region", { name: t("Declared CLI commands") })).toContainText("Echo text");
        await expect(dialog(page).getByRole("region", { name: t("Declared MCP tools") })).toContainText("Echo text");
        const resources = dialog(page).getByRole("region", { name: t("Resources provided when enabled") });
        await expect(resources).toContainText("https://new.invalid/source.json");
        await expect(resources).not.toContainText("https://old.invalid/source.json");
        await page.screenshot({ path: testInfo.outputPath("update-review-" + locale + ".png"), animations: "disabled" });
        expect(await calls(page, "extensions.applyUpdate")).toHaveLength(0);
    });
}
