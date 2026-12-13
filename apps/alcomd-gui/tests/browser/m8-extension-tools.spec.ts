import { openLocalExtensionInstall } from "./extension-install-entry";
import { expect, test } from "@playwright/test";
const route = "/browser-harness.html?route=%2Fextensions%2Fcom.example.alpha&state=ready&h4-management=1&m8-tool-provider=1";
test("both kinds of entry expose names and schemas through the keyboard", async ({ page }) => {
    await page.goto(route);
    for (const name of ["Declared CLI commands", "Declared MCP tools"]) {
        const tools = page.getByRole("region", { name });
        await tools.locator("summary").first().focus();
        await page.keyboard.press("Enter");
        await expect(tools.getByText("Echo text", { exact: false })).toBeVisible();
        await expect(tools.getByText("Input schema").first()).toBeVisible();
        await expect(tools.getByText("Output schema").first()).toBeVisible();
        await expect(tools.locator("pre").first()).toContainText("object");
    }
});
for (const colorScheme of ["light", "dark"] as const) {
    test(`provider ${colorScheme} package review and long details fit a narrow window`, async ({ browser, baseURL }) => {
        const context = await browser.newContext({ baseURL, viewport: { width: 640, height: 700 }, colorScheme });
        const page = await context.newPage(); await page.goto(route);
        const tools = page.getByRole("region", { name: "Declared MCP tools" });
        await expect(tools.getByText("Echo text", { exact: false })).toBeVisible();
        await tools.scrollIntoViewIfNeeded();
        expect(await tools.evaluate((element) => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
        await page.screenshot({ path: `target/m8-extension-tools/provider-details-${colorScheme}.png`, fullPage: true });
        await page.goto("/browser-harness.html?route=%2Fextensions&state=ready&h4-management=1&m8-tool-provider=1");
        await openLocalExtensionInstall(page);
        const dialog = page.locator("md-dialog[open]");
        await dialog.getByLabel("Extension package", { exact: true }).fill("C:\\Fixture\\provider.alcomdextension");
        await dialog.getByRole("button", { name: "Preview extension", exact: true }).click();
        await expect(dialog.getByRole("region", { name: "Declared MCP tools" })).toBeVisible();
        await expect(dialog.getByRole("region", { name: "Declared CLI commands" })).toBeVisible();
        await expect(dialog.getByRole("switch")).toHaveCount(0);
        const preview = dialog.getByRole("region", { name: "Declared MCP tools" });
        expect(await preview.evaluate((element) => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
        await dialog.getByRole("button", { name: "Install extension", exact: true }).scrollIntoViewIfNeeded();
        await expect(dialog.getByRole("button", { name: "Install extension", exact: true })).toBeEnabled();
        await page.screenshot({ path: `target/m8-extension-tools/provider-review-${colorScheme}.png`, fullPage: true });
        await dialog.getByRole("button", { name: "Close", exact: true }).click();
        expect(await page.evaluate(() => window.h4Management.requests.filter((r) => r.method === "extensions.applyInstall").length)).toBe(0);
        await context.close();
    });
}
