import { expect, test, type Page } from "@playwright/test";
import { createTranslator } from "../../src/i18n";

for (const locale of ["en-US", "zh-CN", "ja-JP"] as const) {
    test(`Settings switches the remaining shared segments in ${locale}`, async ({ page }, testInfo) => {
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.goto("/browser-harness.html?route=/settings&state=ready");
        let navigation = page.locator(".resource-navigation");
        await expect(navigation.getByRole("button")).toHaveCount(4);
        await expect(page).toHaveURL(/\/settings\/general$/);
        if (locale !== "en-US") {
            await navigation.getByRole("button").nth(2).click();
            await page.locator("#settings-locale").evaluate((element, value) => {
                (element as HTMLElement & { select(value: string): void }).select(value);
                element.dispatchEvent(new Event("change", { bubbles: true }));
            }, locale);
            await expect(page.locator("html")).toHaveAttribute("lang", locale);
            await navigation.getByRole("button").first().click();
        }
        const t = createTranslator(locale);
        navigation = page.getByRole("navigation", { name: t("Settings sections"), exact: true });
        const labels = [t("General"), t("Associations"), t("Appearance"), t("Clients")];
        const paths = ["/settings/general", "/settings/associations", "/settings/appearance", "/settings/clients"];
        await expect(navigation.getByRole("button")).toHaveText(labels);
        await expect(navigation.locator(".os-scrollbar")).toHaveCount(0);
        await expect(navigation).toHaveCSS("overflow", "visible");
        const writes = await page.evaluate(() => window.settingsRequests.length);
        const path = page.locator("#settings-projectDirectory");
        const original = await path.elementHandle();
        const regions = [
            [t("Projects"), t("Backups"), t("Network")],
            [t("Desktop associations"), t("Unity Hub Path"), t("Unity installations"), t("Default Unity launch arguments")],
            [t("Appearance"), t("Window"), t("Theme")],
            [t("Native clients"), t("AI clients")],
        ];
        await expect(page.getByRole("region", { name: t("Packages"), exact: true, includeHidden: true })).toHaveCount(0);
        for (let index = 0; index < labels.length; index++) {
            await navigation.getByRole("button").nth(index).click();
            await expect(page).toHaveURL(url => url.pathname === paths[index]);
            await expect(navigation.getByRole("button", { pressed: true })).toHaveCount(1);
            await expect(navigation.getByRole("button").nth(index)).toHaveAttribute("aria-pressed", "true");
            await expect(page.locator(".settings-section:visible").getByRole("heading", { level: 2 })).toHaveText(regions[index]!);
            for (const name of regions.flat()) {
                const region = page.getByRole("region", { name, exact: true });
                if (regions[index]!.includes(name)) await expect(region).toBeVisible();
                else await expect(region).toHaveCount(0);
            }
        }
        await navigation.getByRole("button").first().click();
        expect(await path.evaluate((element, first) => element === first, original)).toBe(true);
        expect(await page.evaluate(() => window.settingsRequests.length)).toBe(writes);
        await expect(page.locator(".settings-workspace").getByRole("button", { name: t("Technical Logs"), exact: true })).toHaveCount(0);
        const bounds = (await page.locator("#main-content").boundingBox())!;
        const group = (await navigation.boundingBox())!;
        expect(group.x + group.width).toBeLessThanOrEqual(bounds.x + bounds.width);
        await page.screenshot({ path: testInfo.outputPath(`settings-${locale}.png`), animations: "disabled" });
    });
}

test("Settings child routes open directly and follow browser history", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings/appearance&state=ready");
    const navigation = page.getByRole("navigation", { name: "Settings sections", exact: true });
    const appearance = navigation.getByRole("button", { name: "Appearance", exact: true });
    const clients = navigation.getByRole("button", { name: "Clients", exact: true });
    const sidebar = page.locator("#primary-navigation .navigation-item").filter({
        has: page.locator(".navigation-item-label", { hasText: /^Settings$/ })
    });
    await expect(appearance).toHaveAttribute("aria-pressed", "true");
    await expect(sidebar).toHaveAttribute("data-aria-current", "page");
    await expect(page.getByRole("form", { name: "Theme", exact: true })).toBeVisible();

    await clients.click();
    await expect(page).toHaveURL(/\/settings\/clients$/);
    await expect(clients).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByRole("table", { name: "Native clients", exact: true })).toBeVisible();
    await page.goBack();
    await expect(page).toHaveURL(/\/settings\/appearance$/);
    await expect(appearance).toHaveAttribute("aria-pressed", "true");
    await page.goForward();
    await expect(clients).toHaveAttribute("aria-pressed", "true");
    await expect(sidebar).toHaveAttribute("data-aria-current", "page");
    await navigation.getByRole("button", { name: "General", exact: true }).click();
    await expect(page).toHaveURL(/\/settings\/general$/);
    await expect(page.getByRole("textbox", { name: "Default project location", exact: true })).toBeVisible();
    await page.goBack();
    await expect(page).toHaveURL(/\/settings\/clients$/);
    await expect(clients).toHaveAttribute("aria-pressed", "true");
});

const clientMethods = ["aiClientsList", "aiRuntimeSnapshot", "clientsList"];

function holdClientReads() {
    window.clientReadGate = method => new Promise<void>(resolve => {
        window.addEventListener(`release-${method}`, () => resolve(), { once: true });
    });
}

function releaseClientReads(methods: string[]) {
    delete window.clientReadGate;
    for (const method of methods) window.dispatchEvent(new Event(`release-${method}`));
}

function clientReads(page: Page) {
    return page.evaluate(methods => window.coreEvents.rpcRequests.map(({ method }) => method)
        .filter(method => methods.includes(method)).sort(), clientMethods);
}

function clientTables(page: Page) {
    return {
        native: page.getByRole("region", { name: "Native clients", exact: true }),
        ai: page.getByRole("region", { name: "AI clients", exact: true }),
    };
}

async function openSettingsWithHeldClients(page: Page) {
    await page.clock.install();
    await page.addInitScript(holdClientReads);
    await page.goto("/browser-harness.html?route=/settings&state=ready&seedAiLoading=1");
    await expect(page.locator("#settings-projectDirectory")).toBeVisible();
    await page.clock.pauseAt(await page.evaluate(() => Date.now() + 1_000));
    expect(await clientReads(page)).toEqual([]);
    return page.getByRole("navigation", { name: "Settings sections", exact: true })
        .getByRole("button", { name: "Clients", exact: true });
}

test("Client tab hover prepares a quick first read that appears with the rows", async ({ page }) => {
    const clients = await openSettingsWithHeldClients(page);
    await clients.dispatchEvent("pointerover", { pointerType: "mouse", isPrimary: true, composed: true });
    await page.clock.runFor(49);
    expect(await clientReads(page)).toEqual([]);
    await page.clock.runFor(1);
    await expect.poll(() => clientReads(page)).toEqual(clientMethods);
    await expect(page).toHaveURL(/\/settings\/general$/);
    await expect(page.locator("#settings-projectDirectory")).toBeVisible();
    await page.evaluate(() => {
        window.clientLoadingShown = false;
        new MutationObserver(records => {
            for (const record of records) for (const node of record.addedNodes) {
                if (node instanceof Element && (node.matches("md-linear-progress") || node.querySelector("md-linear-progress"))) {
                    window.clientLoadingShown = true;
                }
            }
        }).observe(document.getElementById("main-content")!, { childList: true, subtree: true });
    });
    await clients.evaluate((button: HTMLElement) => button.click());
    await page.clock.runFor(50);
    await expect(page.locator("#settings-projectDirectory")).toBeVisible();
    await page.evaluate(releaseClientReads, clientMethods);
    const { native, ai } = clientTables(page);
    await expect(native.getByRole("cell", { name: /Installed GUI/ })).toBeVisible();
    await expect(ai.getByText("Offline assistant", { exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.clientLoadingShown)).toBe(false);
    expect(await clientReads(page)).toEqual(clientMethods);
    await page.clock.resume();
});

test("Client tab waits for 99ms and shows its loading sections at the 100ms deadline", async ({ page }) => {
    const clients = await openSettingsWithHeldClients(page);
    await clients.dispatchEvent("pointerdown", { pointerType: "mouse", isPrimary: true, button: 0, composed: true });
    await expect.poll(() => clientReads(page)).toEqual(clientMethods);
    await expect(page).toHaveURL(/\/settings\/general$/);
    await clients.evaluate((button: HTMLElement) => button.click());
    await page.clock.runFor(99);
    await expect(page.locator("#settings-projectDirectory")).toBeVisible();
    const { native, ai } = clientTables(page);
    await expect(native).toHaveCount(0);
    await expect(ai).toHaveCount(0);
    await page.clock.runFor(1);
    await expect(clients).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator("#settings-projectDirectory")).toBeHidden();
    for (const section of [native, ai]) {
        await expect(section.getByRole("progressbar", { name: "Loading" })).toBeVisible();
        await expect(section.getByRole("table")).toHaveCount(0);
    }
    await page.clock.resume();
    await page.evaluate(() => window.dispatchEvent(new Event("release-clientsList")));
    await expect(native.getByRole("cell", { name: /Installed GUI/ })).toBeVisible();
    await expect(ai.getByRole("progressbar", { name: "Loading" })).toBeVisible();
    await page.evaluate(releaseClientReads, clientMethods);
    await expect(ai.getByText("Offline assistant", { exact: true })).toBeVisible();
    expect(await clientReads(page)).toEqual(clientMethods);
});

test("Leaving the Client tab discards its visit and reentry reads both lists again", async ({ page }) => {
    const clients = await openSettingsWithHeldClients(page);
    await clients.focus();
    await expect.poll(() => clientReads(page)).toEqual(clientMethods);
    await clients.evaluate((button: HTMLElement) => button.click());
    await page.clock.runFor(50);
    await page.evaluate(() => window.history.back());
    await expect(page).toHaveURL(/\/settings\/general$/);
    await page.evaluate(releaseClientReads, clientMethods);
    await page.clock.runFor(100);
    await expect(page.locator("#settings-projectDirectory")).toBeVisible();
    const { native, ai } = clientTables(page);
    const tables = page.locator('table[aria-label="Native clients"]').or(page.getByText("Offline assistant", { exact: true }));
    await expect(tables).toHaveCount(0);

    await clients.evaluate((button: HTMLElement) => button.click());
    await expect(native.getByRole("cell", { name: /Installed GUI/ })).toBeVisible();
    await expect(ai.getByText("Offline assistant", { exact: true })).toBeVisible();
    await expect.poll(() => clientReads(page)).toEqual([...clientMethods, ...clientMethods].sort());
    await page.evaluate(() => window.history.back());
    await expect(page).toHaveURL(/\/settings\/general$/);
    await expect(tables).toHaveCount(0);
    await page.clock.resume();
});

test("Manual client refresh keeps both lists populated", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings/clients&state=ready&seedAiLoading=1");
    const { native, ai } = clientTables(page);
    const gui = native.getByRole("cell", { name: /Installed GUI/ });
    const assistant = ai.getByText("Offline assistant", { exact: true });
    await expect(gui).toBeVisible();
    await expect(assistant).toBeVisible();
    await page.evaluate(holdClientReads);
    const refreshButtons = [
        native.getByRole("button", { name: "Refresh list", exact: true }),
        ai.locator(":scope > md-text-button").getByRole("button", { name: "Refresh list", exact: true })
    ];
    for (const refresh of refreshButtons) {
        await refresh.click();
        await expect(refresh).toBeDisabled();
    }
    for (const section of [native, ai]) await expect(section.getByRole("progressbar")).toHaveCount(0);
    await expect(gui).toBeVisible();
    await expect(assistant).toBeVisible();
    await page.evaluate(releaseClientReads, clientMethods);
    for (const refresh of refreshButtons) await expect(refresh).toBeEnabled();
});

test("changing settings groups keeps field instances and serializes edits made before leaving", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings&h5-settings=1");
    const navigation = page.getByRole("navigation", { name: "Settings sections", exact: true });
    const path = page.getByRole("textbox", { name: "Default project location", exact: true });
    await expect(path).toHaveValue("C:\\Fixture");
    const original = await page.locator("#settings-projectDirectory").elementHandle();
    const value = "D:\\Projects after switching";
    await path.fill(value);
    await navigation.getByRole("button", { name: "Associations", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.h5Settings.commits.length)).toBe(1);
    await navigation.getByRole("button", { name: "Appearance", exact: true }).click();
    await page.getByRole("checkbox", { name: "Remember window size and maximized state", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.h5Settings.commits.length)).toBe(2);
    expect(await page.evaluate(() => window.h5Settings.commits.map(item => Object.keys(item.update)))).toEqual([["paths"], ["window"]]);
    await navigation.getByRole("button", { name: "General", exact: true }).click();
    await expect(path).toHaveValue(value);
    expect(await page.locator("#settings-projectDirectory").evaluate((element, first) => element === first, original)).toBe(true);
    await expect(page.getByRole("textbox", { name: "Default backup location", exact: true })).toHaveValue("C:\\Fixture\\Backups");
});

test("Settings groups remain keyboard reachable in an 800px desktop window", async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 800 });
    await page.goto("/browser-harness.html?route=/settings&state=ready");
    const navigation = page.getByRole("navigation", { name: "Settings sections", exact: true });
    await navigation.getByRole("button", { name: "General", exact: true }).focus();
    for (const name of ["Associations", "Appearance"]) {
        await page.keyboard.press("Tab");
        const button = navigation.getByRole("button", { name, exact: true });
        await expect(button).toBeFocused();
        await page.keyboard.press("Space");
        await expect(button).toHaveAttribute("aria-pressed", "true");
        const box = (await button.boundingBox())!;
        expect(box.x + box.width).toBeLessThanOrEqual(800);
    }
    await expect(page.getByRole("form", { name: "Theme", exact: true })).toBeVisible();
});

test("the obsolete global Unity route no longer opens a second settings page", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/unity");
    await expect(page.getByRole("heading", { name: "Page not found", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "Manage installations", exact: true })).toHaveCount(0);
});
