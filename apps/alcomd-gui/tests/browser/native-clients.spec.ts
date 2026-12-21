import { expect, test } from "@playwright/test";

test("Settings shows one native row per client and keeps installed clients visible offline", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings/clients&state=ready&multipleNativeConnections=1");
    const clients = page.getByRole("region", { name: "Native clients", exact: true });
    const named = clients.getByRole("row", { name: /Connected GUI/ });
    await expect(named).toHaveCount(1);
    await expect(named.getByRole("cell", { name: "IPC", exact: true })).toBeVisible();
    await expect(named.getByRole("cell", { name: "Connected", exact: true })).toBeVisible();
    await expect(named.getByRole("cell", { name: "2", exact: true })).toBeVisible();
    for (const clientName of ["alcomd", "Third-party client"]) {
        const installed = clients.getByRole("row").filter({ has: page.getByRole("cell", { name: clientName, exact: true }) });
        await expect(installed).toHaveCount(1);
        await expect(installed.getByRole("cell", { name: "Offline", exact: true })).toBeVisible();
        await expect(installed.getByRole("cell", { name: "0", exact: true })).toBeVisible();
    }
    await expect(clients.getByRole("row", { name: /Unnamed client/ }).getByRole("cell", { name: "1", exact: true })).toBeVisible();
    await expect(clients.getByRole("columnheader", { name: "Connection count", exact: true })).toBeVisible();
    await expect(clients.getByRole("columnheader", { name: "Connection ID", exact: true })).toHaveCount(0);
    await expect(clients.getByRole("button")).toHaveCount(1);
    await page.evaluate(() => { window.uninstalledClientFixture = "alcomd"; });
    await clients.getByRole("button", { name: "Refresh list", exact: true }).click();
    await expect(clients.getByRole("cell", { name: "alcomd", exact: true })).toHaveCount(0);
    await expect(clients.getByRole("cell", { name: "Third-party client", exact: true })).toBeVisible();
});

test("Settings keeps the native client offline on the next observation", async ({ page }) => {
    await page.clock.install();
    await page.goto("/browser-harness.html?route=/settings/clients&state=ready");
    const clients = page.getByRole("region", { name: "Native clients", exact: true });
    const client = clients.getByRole("row", { name: /Connected GUI/ });
    await expect(client.getByRole("cell", { name: "Connected", exact: true })).toBeVisible();
    await page.evaluate(() => { window.disconnectedClientFixture = true; });
    await page.clock.runFor(2100);
    await expect(client).toHaveCount(1);
    await expect(client.getByRole("cell", { name: "Offline", exact: true })).toBeVisible();
    await expect(client.getByRole("cell", { name: "0", exact: true })).toBeVisible();
});
