import { expect, test, type Page } from "@playwright/test";
import { createTranslator } from "../../src/i18n";

async function actions(page: Page) {
    return page.evaluate(() => window.resourceRequests
        .filter((request) => request.method.startsWith("gui_product_update_") || request.method === "gui_open_store_updates")
        .map((request) => (request.params as { action: string }).action)
        .filter((action) => action !== "status"));
}

test.describe("AppImageMenu", () => {
    const about = "/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=";
    for (const fixture of ["menu", "menu-repair"]) {
        test(fixture + " can be enabled and removed", async ({ page }) => {
            await page.goto(about + fixture);
            const menu = page.getByRole("region", { name: "Applications menu" });
            const add = menu.getByRole("button", { name: "Add to applications menu" });
            await (fixture === "menu" ? add : menu.getByRole("button", { name: "Repair menu entry" })).click();
            await expect(menu.getByRole("status")).toHaveText("This AppImage is in your applications menu.");
            await menu.getByRole("button", { name: "Remove menu entry" }).click();
            await expect(add).toBeVisible();
        });
    }
    test("preserves external entries and reports write errors", async ({ page }) => {
        const menu = page.getByRole("region", { name: "Applications menu" });
        await page.goto(about + "menu-conflict");
        await expect(menu.getByRole("status")).toContainText("preserved");
        await expect(menu.getByRole("button")).toHaveCount(0);
        await page.goto(about + "menu-error");
        await menu.getByRole("button", { name: "Add to applications menu" }).click();
        await expect(menu.getByRole("alert")).toContainText("Could not update");
        await page.goto(about + "deb");
        await expect(page.getByRole("region", { name: "Product updates" })).toBeVisible();
        await expect(menu).toHaveCount(0);
    });
});

for (const format of ["normal", "deb"]) {
    test("checks, downloads the selected version and confirms restart from About for " + format, async ({ page }) => {
        await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=" + format);
        if (format === "deb") {
            const section = page.getByRole("region", { name: "Product updates" });
            await expect(section.getByRole("status")).toContainText("APT");
            await expect(section.getByRole("button")).toHaveCount(1);
            expect(await actions(page)).toEqual([]);
        }
        const updates = page.getByRole("region", { name: "Product updates" });
        await updates.getByRole("button", { name: "Check for updates" }).click();
        await expect(updates.getByRole("status")).toHaveText("Version 4.0.0-alpha.1 is available (20 MiB).");
        expect(await actions(page)).toEqual(["check"]);
        await updates.getByRole("button", { name: "Download update" }).click();
        await expect(updates.getByRole("status")).toHaveText("Version 4.0.0-alpha.1 is ready to install.");
        await updates.getByRole("button", { name: "Install and restart" }).click();
        const confirmation = page.locator('md-dialog[open][data-aria-label="Install and restart"]');
        await expect(confirmation).toBeVisible();
        if (format === "deb") {
            await confirmation.getByRole("button", { name: "Cancel" }).click();
            await expect(confirmation).toHaveCount(0);
            expect(await actions(page)).toEqual(["check", "download"]);
            await updates.getByRole("button", { name: "Install and restart" }).click();
        }
        expect(await actions(page)).toEqual(["check", "download"]);
        await confirmation.getByRole("button", { name: "Install and restart" }).click();
        await expect(updates.getByRole("status")).toHaveText("Restarting to complete the update…");
        expect(await actions(page)).toEqual(["check", "download", "install"]);
        expect(await page.evaluate(() => window.resourceRequests
            .filter(({ method }) => ["gui_product_update_download", "gui_product_update_install"].includes(method))
            .map(request => (request.params as { params: unknown }).params)))
            .toEqual([{ version: "4.0.0-alpha.1" }, { version: "4.0.0-alpha.1", confirm: true }]);
    });
}

test("cancels the transfer without sending an installation request", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=cancel");
    const updates = page.getByRole("region", { name: "Product updates" });
    await updates.getByRole("button", { name: "Check for updates" }).click();
    await updates.getByRole("button", { name: "Download update" }).click();
    await expect(updates.getByRole("status")).toHaveText("Downloading the signed update…");
    await updates.getByRole("button", { name: "Cancel" }).click();
    await expect(updates.getByRole("button", { name: "Check for updates" })).toBeVisible();
    expect(await actions(page)).toEqual(["check", "download", "cancel"]);
});

test("opens the verified Inno installer without a second confirmation and can retry", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=inno");
    const updates = page.getByRole("region", { name: "Product updates" });
    await updates.getByRole("button", { name: "Check for updates" }).click();
    await updates.getByRole("button", { name: "Download update" }).click();
    const open = updates.getByRole("button", { name: "Open installer" });
    await open.click();
    await expect(updates.getByRole("status")).toHaveText("Continue or cancel in the ALCOMD installer.");
    await expect(page.locator("md-dialog[open]")).toHaveCount(0);
    expect(await actions(page)).toEqual(["check", "download", "install"]);
    await expect(open).toBeVisible();
    await open.click();
    expect(await actions(page)).toEqual(["check", "download", "install", "install"]);
});

test("offers only the Microsoft Store update action for a Store package", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=store");
    const updates = page.getByRole("region", { name: "Product updates" });
    await expect(updates.getByRole("status")).toHaveText("Microsoft Store manages updates for this installation.");
    await expect(updates.getByRole("button")).toHaveCount(1);
    await updates.getByRole("button", { name: "Open Microsoft Store updates" }).click();
    expect(await actions(page)).toEqual(["openStore"]);
});

test("observes a version prepared by another client without starting an update", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=external");
    const updates = page.getByRole("region", { name: "Product updates" });
    await expect(updates.getByRole("button", { name: "Check for updates" })).toBeVisible();
    await page.evaluate(() => { window.dispatchEvent(new Event("fixture-update-ready")); });
    await expect(updates.getByRole("button", { name: "Install and restart" })).toBeVisible({ timeout: 12000 });
    expect(await actions(page)).toEqual([]);
});

test("a failed Store launch keeps the Store action and never starts a direct update", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=store-error");
    const updates = page.getByRole("region", { name: "Product updates" });
    const open = updates.getByRole("button", { name: "Open Microsoft Store updates" });
    await open.click();
    await expect(updates.getByRole("alert")).toContainText("Could not open Microsoft Store");
    await expect(updates.getByRole("button")).toHaveCount(1);
    await open.click();
    await expect(updates.getByRole("alert")).toHaveCount(0);
    expect(await actions(page)).toEqual(["openStore", "openStore"]);
});

test("a failed initial status read only offers to read again", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=status-error");
    const updates = page.getByRole("region", { name: "Product updates" });
    await expect(updates.getByRole("alert")).toContainText("Could not read the update status");
    await expect(updates.getByRole("button")).toHaveCount(1);
    await page.evaluate(() => window.dispatchEvent(new Event("fixture-update-reconnected")));
    await updates.getByRole("button", { name: "Refresh update status" }).click();
    await expect(updates.getByRole("button", { name: "Open Microsoft Store updates" })).toBeVisible();
    expect(await actions(page)).toEqual([]);
});

test("a lost download reply recovers the ready version without resubmission", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=lost-download");
    const updates = page.getByRole("region", { name: "Product updates" });
    await updates.getByRole("button", { name: "Check for updates" }).click();
    await updates.getByRole("button", { name: "Download update" }).click();
    await expect(updates.getByRole("alert")).toContainText("The update request was not confirmed");
    await updates.getByRole("button", { name: "Refresh update status" }).click();
    await expect(updates.getByRole("button", { name: "Install and restart" })).toBeVisible();
    expect(await actions(page)).toEqual(["check", "download"]);
});

test("the confirmed restart handoff survives leaving About during installation", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=handoff");
    const updates = page.getByRole("region", { name: "Product updates" });
    await updates.getByRole("button", { name: "Install and restart" }).click();
    await page.locator("md-dialog[open]").getByRole("button", { name: "Install and restart" }).click();
    await expect(updates.getByRole("status")).toHaveText("Preparing installation…");
    await page.evaluate(() => {
        history.pushState(null, "", "/projects");
        window.dispatchEvent(new PopStateEvent("popstate"));
    });
    await expect(updates).toHaveCount(0);
    await page.evaluate(() => window.dispatchEvent(new Event("fixture-handoff-ready")));
    await expect.poll(() => page.evaluate(() =>
        window.resourceRequests.filter((entry) => entry.method === "fixture.restartObserved").length
    )).toBe(1);
    expect(await actions(page)).toEqual(["install"]);
});

test("a lost install reply and a transient read failure do not interrupt a confirmed restart after navigation", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=handoff-lost");
    const updates = page.getByRole("region", { name: "Product updates" });
    await updates.getByRole("button", { name: "Install and restart" }).click();
    await page.locator("md-dialog[open]").getByRole("button", { name: "Install and restart" }).click();
    await expect.poll(() => actions(page)).toEqual(["install"]);
    await page.evaluate(() => {
        history.pushState(null, "", "/projects");
        window.dispatchEvent(new PopStateEvent("popstate"));
    });
    await expect(updates).toHaveCount(0);
    await page.evaluate(() => window.dispatchEvent(new Event("fixture-handoff-ready")));
    await expect.poll(() => page.evaluate(() =>
        window.resourceRequests.filter((entry) => entry.method === "fixture.restartObserved").length
    )).toBe(1);
    expect(await actions(page)).toEqual(["install"]);
});

test("a rejected install keeps confirmation explicit and only refreshes status", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=handoff-rejected");
    const updates = page.getByRole("region", { name: "Product updates" });
    await updates.getByRole("button", { name: "Install and restart" }).click();
    await page.locator("md-dialog[open]").getByRole("button", { name: "Install and restart" }).click();
    await expect(updates.getByRole("alert")).toContainText("The update request was not confirmed");
    await updates.getByRole("button", { name: "Refresh update status" }).click();
    await expect(updates.getByRole("button", { name: "Install and restart" })).toBeVisible();
    await expect(page.locator("md-dialog[open]")).toHaveCount(0);
    expect(await actions(page)).toEqual(["install"]);
});

test("a narrow Chinese MSI screen names the version before the keyboard handoff", async ({ page }, testInfo) => {
    const t = createTranslator("zh-CN");
    await page.setViewportSize({ width: 720, height: 560 });
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=msi&locale=zh-CN");
    const updates = page.getByRole("region", { name: t("Product updates") });
    await expect(updates.getByRole("status")).toContainText("Windows Installer");
    await updates.getByRole("button", { name: t("Check for updates") }).click();
    await updates.getByRole("button", { name: t("Download update") }).click();
    const open = updates.getByRole("button", { name: t("Open installer") });
    await expect(open).toBeVisible();
    await page.keyboard.press("Tab");
    await expect(open).toBeFocused();
    await expect(open).toBeInViewport({ ratio: 1 });
    await expect(updates.getByRole("status")).toContainText("4.0.0-alpha.1");
    await page.screenshot({ path: testInfo.outputPath("msi-review.png") });
    expect(await actions(page)).toEqual(["check", "download"]);
    await page.keyboard.press("Enter");
    await expect.poll(() => actions(page)).toEqual(["check", "download", "install"]);
});

test("a narrow Japanese Sparkle error offers a keyboard route to the official website", async ({ page }, testInfo) => {
    const t = createTranslator("ja-JP");
    await page.setViewportSize({ width: 720, height: 560 });
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=dmg-error&locale=ja-JP");
    const updates = page.getByRole("region", { name: t("Product updates") });
    await updates.getByRole("button", { name: t("Check for updates") }).click();
    await expect(updates.getByRole("alert")).toContainText("DMG");
    const site = updates.getByRole("button", { name: t("Open the official website") });
    await page.keyboard.press("Tab");
    await expect(site).toBeFocused();
    await expect(site).toBeInViewport({ ratio: 1 });
    expect(await updates.evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true);
    await page.screenshot({ path: testInfo.outputPath("sparkle-retry.png") });
    await page.keyboard.press("Enter");
    await expect.poll(() => actions(page)).toEqual(["check", "open_downloads"]);
});

test("MSI can check and download before opening Windows Installer for the selected version", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=msi");
    const updates = page.getByRole("region", { name: "Product updates" });
    await expect(updates.getByRole("status")).toContainText("Windows Installer");
    await updates.getByRole("button", { name: "Check for updates" }).click();
    await updates.getByRole("button", { name: "Download update" }).click();
    const open = updates.getByRole("button", { name: "Open installer" });
    await expect(open).toBeVisible();
    expect(await actions(page)).toEqual(["check", "download"]);
    await open.click();
    await expect(updates.getByRole("status")).toContainText("Continue or cancel");
    const request = await page.evaluate(() => window.resourceRequests.find((row) => row.method === "gui_product_update_install"));
    expect(request?.params).toEqual({ action: "install", params: { confirm: true, version: "4.0.0-alpha.1" } });
});

test("DEB can be checked again after a cancelled or failed installation", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=deb-error");
    const updates = page.getByRole("region", { name: "Product updates" });
    await expect(updates.getByRole("status")).toContainText("could not finish");
    await expect(updates.getByRole("status")).toContainText("authorize");
    await updates.getByRole("button", { name: "Check for updates" }).click();
    await expect(updates.getByRole("button", { name: "Download update" })).toBeVisible();
    expect(await actions(page)).toEqual(["check"]);
});

for (const [format, guidance, button, action] of [
    ["dmg", "Sparkle", "Check for updates", "check"],
] as const) {
    test("About explains the native update path for " + format, async ({ page }) => {
        await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=" + format);
        const updates = page.getByRole("region", { name: "Product updates" });
        await expect(updates.getByRole("status")).toContainText(guidance);
        await expect(updates.getByRole("button")).toHaveCount(1);
        expect(await actions(page)).toEqual([]);
        await updates.getByRole("button", { name: button }).click();
        await expect.poll(() => actions(page)).toEqual([action]);
        await expect(updates.getByRole("status")).toContainText(guidance);
        await expect(updates.getByRole("button", { name: /install|download update/i })).toHaveCount(0);
    });

    test("The native update path can be retried for " + format, async ({ page }) => {
        await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=" + format + "-error");
        const updates = page.getByRole("region", { name: "Product updates" });
        const launch = updates.getByRole("button", { name: button });
        await launch.click();
        await expect(updates.getByRole("alert")).toContainText("Sparkle");
        await expect(updates.getByRole("button", { name: "Open the official website" })).toBeVisible();
        await launch.click();
        await expect(updates.getByRole("alert")).toHaveCount(0);
        expect(await actions(page)).toEqual([action, action]);
    });
}
