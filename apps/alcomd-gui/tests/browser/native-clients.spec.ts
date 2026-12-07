import { expect, test } from "@playwright/test";

test("Settings lists active native connections with distinct IDs for identical names", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings/clients&state=ready&nativeConnections=1");
    const clients = page.getByRole("region", { name: "Native clients", exact: true });
    const named = clients.getByRole("row", { name: /Connected GUI/ });
    await expect(named).toHaveCount(2);
    for (const id of ["native-gui", "native-gui-2"]) {
        const row = named.filter({ has: page.getByRole("cell", { name: id, exact: true }) });
        await expect(row.getByRole("cell", { name: "IPC", exact: true })).toBeVisible();
        await expect(row.getByRole("cell", { name: "Connected", exact: true })).toBeVisible();
    }
    await expect(clients.getByRole("row", { name: /Unnamed client/ }).getByText("native-unnamed")).toBeVisible();
    await expect(clients.getByRole("button")).toHaveCount(1);
});

test("Settings removes disconnected native rows on the next observation", async ({ page }) => {
    await page.clock.install();
    await page.goto("/browser-harness.html?route=/settings/clients&state=ready");
    const clients = page.getByRole("region", { name: "Native clients", exact: true });
    const client = clients.getByRole("row", { name: /Connected GUI/ });
    await expect(client).toBeVisible();
    await page.evaluate(() => { window.disconnectedClientFixture = true; });
    await page.clock.runFor(2100);
    await expect(client).toHaveCount(0);
    await expect(clients.getByText("No active connections.")).toBeVisible();
});
