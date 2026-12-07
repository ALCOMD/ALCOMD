import { expect, test } from "@playwright/test";

const route = "/browser-harness.html?route=/settings/clients&state=ready";

test("Settings displays an AI client in one row across known MCP transports", async ({ page }) => {
    await page.goto(route + "&allMcpTransports=1");
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    const named = clients.getByRole("row", { name: /Connected assistant/ });
    await expect(named).toHaveCount(1);
    await expect(named.getByRole("cell", { name: "STDIO, HTTP", exact: true })).toBeVisible();
    await expect(named.getByRole("cell", { name: "Active", exact: true })).toBeVisible();
    await expect(named.getByRole("cell", { name: "2", exact: true })).toBeVisible();
    const unnamed = clients.getByRole("row", { name: /Unnamed client/ });
    await expect(unnamed).toHaveCount(1);
    await expect(unnamed.getByRole("cell", { name: "HTTP, HTTPS", exact: true })).toBeVisible();
    await expect(unnamed.getByRole("cell", { name: "Idle", exact: true })).toBeVisible();
    await expect(unnamed.getByRole("cell", { name: "2", exact: true })).toBeVisible();
    await expect(clients.getByRole("button", { name: "Refresh list" })).toBeEnabled();
    await expect(clients.getByRole("button")).toHaveCount(1);
    await expect(page.getByRole("heading", { name: /OAuth|management requests/ })).toHaveCount(0);
});

test("Settings keeps a named AI client offline while unnamed live observations disappear", async ({ page }) => {
    await page.clock.install();
    await page.goto(route + "&allMcpTransports=1");
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    const assistant = clients.getByRole("row", { name: /Connected assistant/ });
    await expect(assistant.getByRole("cell", { name: "Active", exact: true })).toBeVisible();
    await expect(clients.getByRole("row", { name: /Unnamed client/ })).toBeVisible();
    await page.evaluate(() => { window.disconnectedClientFixture = true; });
    await page.clock.runFor(2100);
    await expect(assistant.getByRole("cell", { name: "Offline", exact: true })).toBeVisible();
    await expect(assistant.getByRole("cell", { name: "0", exact: true })).toBeVisible();
    await expect(assistant.getByRole("cell", { name: "STDIO, HTTP", exact: true })).toBeVisible();
    await expect(clients.getByRole("row", { name: /Unnamed client/ })).toHaveCount(0);
});

test("Settings displays a partial AI catalog without implying completeness", async ({ page }) => {
    await page.goto(route + "&partialAiCatalog=1");
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    await expect(clients.getByRole("row", { name: /Connected assistant/ })).toBeVisible();
    await expect(clients.getByText("Some client information could not be displayed.")).toBeVisible();
    await expect(clients.getByText("No clients to display.")).toHaveCount(0);
});

test("AI catalog failure does not block the native list", async ({ page }) => {
    await page.goto(route + "&aiCatalogUnavailable=1");
    const native = page.getByRole("region", { name: "Native clients", exact: true });
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    await expect(native.getByRole("row", { name: /Connected GUI/ })).toBeVisible();
    await expect(clients.getByRole("table")).toHaveCount(0);
    await expect(clients.getByRole("button", { name: "Refresh list" })).toBeEnabled();
});
