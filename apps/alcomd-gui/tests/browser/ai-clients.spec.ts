import { expect, test } from "@playwright/test";

const route = "/browser-harness.html?route=/settings/clients&state=ready";

test("Settings displays the three MCP transports and optional client names", async ({ page }) => {
    await page.goto(route + "&allMcpTransports=1");
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    const stdio = clients.getByRole("row", { name: /Connected assistant/ });
    await expect(stdio.getByRole("cell", { name: "STDIO", exact: true })).toBeVisible();
    await expect(stdio.getByRole("cell", { name: "Active", exact: true })).toBeVisible();
    for (const transport of ["HTTP", "HTTPS"]) {
        const row = clients.getByRole("row").filter({ has: page.getByRole("cell", { name: transport, exact: true }) });
        await expect(row.getByRole("cell", { name: "Unnamed client", exact: true })).toBeVisible();
        await expect(row.getByRole("cell", { name: "Idle", exact: true })).toBeVisible();
    }
    await expect(clients.getByRole("button", { name: "Refresh list" })).toBeEnabled();
    await expect(clients.getByRole("button")).toHaveCount(1);
    await expect(page.getByRole("heading", { name: /OAuth|management requests/ })).toHaveCount(0);
});

test("Settings removes disconnected MCP rows on the next observation", async ({ page }) => {
    await page.clock.install();
    await page.goto(route + "&allMcpTransports=1");
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    const assistant = clients.getByRole("row", { name: /Connected assistant/ });
    await expect(assistant).toBeVisible();
    await page.evaluate(() => { window.disconnectedClientFixture = true; });
    await page.clock.runFor(2100);
    await expect(assistant).toHaveCount(0);
    await expect(clients.getByText("No active connections.", { exact: true })).toBeVisible();
});

test("Settings displays partial MCP observations without implying completeness", async ({ page }) => {
    await page.goto(route + "&mcpObservationTruncated=1");
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    await expect(clients.getByRole("row", { name: /Connected assistant/ })).toBeVisible();
    await expect(clients.getByText("Some connections could not be displayed.")).toBeVisible();
    await expect(clients.getByText("No active connections.")).toHaveCount(0);
});

test("MCP observation failure does not block the native list", async ({ page }) => {
    await page.goto(route + "&mcpObservationUnavailable=1");
    const native = page.getByRole("region", { name: "Native clients", exact: true });
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    await expect(native.getByRole("row", { name: /Connected GUI/ })).toBeVisible();
    await expect(clients.getByRole("table")).toHaveCount(0);
    await expect(clients.getByRole("button", { name: "Refresh list" })).toBeEnabled();
});
