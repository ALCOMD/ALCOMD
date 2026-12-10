import { expect, test, type Page } from "@playwright/test";

async function actions(page: Page) {
    return page.evaluate(() => window.resourceRequests
        .filter((request) => request.method === "gui_product_update")
        .map((request) => (request.params as { action: string }).action)
        .filter((action) => action !== "status"));
}

test("checks, downloads the selected version and confirms restart from About", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fabout&state=ready&product-update-fixture=normal");
    const updates = page.getByRole("region", { name: "Product updates" });
    await updates.getByRole("button", { name: "Check for updates" }).click();
    await expect(updates.getByRole("status")).toHaveText("Version 4.0.0-alpha.1 is available (20 MiB).");
    expect(await actions(page)).toEqual(["check"]);
    await updates.getByRole("button", { name: "Download update" }).click();
    await expect(updates.getByRole("status")).toHaveText("Version 4.0.0-alpha.1 is ready to install.");
    await updates.getByRole("button", { name: "Install and restart" }).click();
    const confirmation = page.locator('md-dialog[open][data-aria-label="Install and restart"]');
    await expect(confirmation).toBeVisible();
    expect(await actions(page)).toEqual(["check", "download"]);
    await confirmation.getByRole("button", { name: "Install and restart" }).click();
    await expect(updates.getByRole("status")).toHaveText("Restarting to complete the update…");
    expect(await actions(page)).toEqual(["check", "download", "install"]);
});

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
