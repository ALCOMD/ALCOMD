import { expect, test } from "@playwright/test";

for (const type of ["upm-avatars", "upm-worlds", "upm-starter", "unknown"]) {
    test(`${type} without a VPM manifest offers Migrate before Manage`, async ({ page }) => {
        await page.goto(`/browser-harness.html?route=/projects&h3=1&project-type=${type}&missing-vpm-manifest=1`);
        const row = page.locator(".projects-list tbody tr").first();
        await expect(row.getByRole("button", { name: "Migrate", exact: true })).toBeEnabled();
        await expect(row.getByRole("button", { name: "Manage", exact: true })).toHaveCount(0);
        await expect(row.getByRole("button", { name: "Open Unity", exact: true })).toBeEnabled();

        await page.getByRole("button", { name: "List view", exact: true }).click();
        const card = page.locator(".project-card").first();
        await card.getByRole("button", { name: "Migrate", exact: true }).click();
        await expect(card.getByRole("button", { name: "Manage", exact: true })).toBeEnabled();
        const requests = await page.evaluate(() => window.resourceRequests.filter((request) => request.method === "projects.initializeVpm"));
        expect(requests).toEqual([{ method: "projects.initializeVpm", params: { projectId: expect.any(String), expectedRevision: 2, idempotencyKey: expect.any(String) } }]);
        await card.getByRole("button", { name: "Manage", exact: true }).click();
        await expect(page.getByRole("heading", { name: "Manage packages", exact: true })).toBeVisible();
    });
}

test("Migrate is disabled when Core does not advertise VPM initialization", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&h3=1&project-type=unknown&missing-vpm-manifest=1&noVpmInitialization=1");
    const row = page.locator(".projects-list tbody tr").first();
    await expect(row.getByRole("button", { name: "Migrate", exact: true })).toBeDisabled();
});

test("a failed initialization leaves the action available and reports the Core error", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&h3=1&project-type=upm-avatars&missing-vpm-manifest=1&failVpmInitialization=1");
    const row = page.locator(".projects-list tbody tr").first();
    const initialize = row.getByRole("button", { name: "Migrate", exact: true });
    await initialize.click();
    await expect(row.locator('[role="alert"][data-notification-error="revision_conflict"]')).toBeVisible();
    await expect(initialize).toBeEnabled();
});

test("Unity 2017 and SDK2 do not prevent initializing an empty VPM manifest", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&h3=1&project-type=legacy-sdk2&project-unity-version=2017.4.28f1&missing-vpm-manifest=1");
    const row = page.locator(".projects-list tbody tr").first();
    await expect(row.getByRole("button", { name: "Migrate", exact: true })).toBeEnabled();
});

test("VPM, unclassified, and UPM projects with a VPM manifest can open Manage", async ({ page }) => {
    for (const type of ["avatars", "unknown", "upm-avatars"]) {
        await page.goto(`/browser-harness.html?route=/projects&h3=1&project-type=${type}`);
        const row = page.locator(".projects-list tbody tr").first();
        await expect(row.getByRole("button", { name: "Manage", exact: true })).toBeEnabled();
    }
});
