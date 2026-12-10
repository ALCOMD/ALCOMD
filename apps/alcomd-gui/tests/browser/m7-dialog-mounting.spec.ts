import { expect, test } from "@playwright/test";
import { observeActionMenuLifecycle, selectActionMenuItem } from "./material-menu-actions";

for (const count of [1, 66]) {
    test(`only the selected repository mounts a dialog with ${count} rows`, async ({ page }) => {
        await page.goto(`/browser-harness.html?route=/resources/repositories${count === 66 ? "&package-refresh-parallel" : ""}`);
        const table = page.getByRole("table", { name: "Repositories" });
        await expect(table.locator("tbody tr")).toHaveCount(count);
        await expect(page.locator("md-dialog")).toHaveCount(0);
        await expect(table.locator("md-menu")).toHaveCount(0);
        const origin = table.getByRole("button", { name: "Manage repository", exact: true }).first();
        await origin.click();
        const dialog = page.getByRole("dialog", { name: "Manage repository" });
        await expect(dialog).toBeVisible();
        await expect(page.locator("md-dialog")).toHaveCount(1);
        await page.locator("md-dialog[open]").getByRole("button", { name: "Close", exact: true }).click();
        await expect(page.locator("md-dialog")).toHaveCount(0);
        await expect(origin).toBeFocused();
        if (count === 66) {
            const order = table.getByRole("button", { name: "Reorder Repository 1", exact: true });
            const lifecycle = await observeActionMenuLifecycle(order);
            try {
                await order.click();
                await lifecycle.evaluate((events) => events.opened);
                await expect(table.locator("md-menu")).toHaveCount(1);
                await page.keyboard.press("Escape");
                await lifecycle.evaluate((events) => events.closed);
            } finally { await lifecycle.dispose(); }
            await expect(table.locator("md-menu")).toHaveCount(0);
            await table.getByRole("button", { name: "Manage repository", exact: true }).nth(1).click();
            await expect(page.locator("md-dialog[open]").getByRole("textbox", { name: "Display name" })).toHaveAttribute("placeholder", "Repository 2");
        }
    });

    test(`project row menus and dialogs mount on demand with ${count} rows`, async ({ page }) => {
        await page.goto(`/browser-harness.html?route=/projects${count === 66 ? "&dialog-many-projects" : ""}`);
        const table = page.getByRole("table", { name: "Projects" });
        await expect(table.locator("tbody tr")).toHaveCount(count);
        await expect(page.locator("md-dialog")).toHaveCount(0);
        await expect(table.locator("md-menu")).toHaveCount(0);
        const row = table.locator("tbody tr").first();
        const actions = row.getByRole("button", { name: /^More actions for / });
        await selectActionMenuItem(actions, page.getByRole("menuitem", { name: "Copy Project", exact: true }));
        const dialog = page.getByRole("dialog", { name: "Copy project" });
        await expect(dialog).toBeVisible();
        await expect(page.locator("md-dialog")).toHaveCount(1);
        await expect(table.locator("md-menu")).toHaveCount(0);
        await page.locator("md-dialog[open]").getByRole("button", { name: "Cancel", exact: true }).click();
        await expect(page.locator("md-dialog")).toHaveCount(0);
        await expect(actions).toBeFocused();
    });
}

test("backup selection and restore use the same dialog and preserve the destination on Back", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects");
    await selectActionMenuItem(page.getByRole("button", { name: "More project creation options" }), page.getByRole("menuitem", { name: "Restore from backup" }));
    const picker = page.getByRole("dialog", { name: "Restore from backup" });
    await expect(picker).toBeVisible();
    const host = page.locator("md-dialog[open]");
    await host.getByRole("textbox", { name: "Backup" }).fill("C:\\Fixture\\Backup.zip");
    const dialogInstance = await page.locator("md-dialog").elementHandle();
    await host.getByRole("button", { name: "Confirm", exact: true }).click();
    const restore = page.getByRole("dialog", { name: "Restore project" });
    await expect(restore).toBeVisible();
    expect(await dialogInstance?.evaluate((element) => element.isConnected)).toBe(true);
    await host.getByRole("textbox", { name: "Project name" }).fill("My project");
    await host.getByRole("textbox", { name: "Parent directory" }).fill("C:\\Fixture\\Alternate");
    await host.getByRole("button", { name: "Back", exact: true }).click();
    await expect(host.getByRole("textbox", { name: "Backup" })).toHaveValue("C:\\Fixture\\Backup.zip");
    await host.getByRole("button", { name: "Confirm", exact: true }).click();
    await expect(host.getByRole("textbox", { name: "Project name" })).toHaveValue("My project");
    await expect(host.getByRole("textbox", { name: "Parent directory" })).toHaveValue("C:\\Fixture\\Alternate");
});
