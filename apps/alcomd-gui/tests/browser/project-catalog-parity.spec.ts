import { expect, test } from "@playwright/test";
import { selectActionMenuItem } from "./material-menu-actions";

test("registering sends the absolute path selected with the standard directory picker", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects");
    await selectActionMenuItem(page.getByRole("button", { name: "More project creation options" }), page.getByRole("menuitem", { name: "Add existing project" }));
    const form = page.locator("md-dialog[open]").filter({ hasText: "Register this project?" });
    await expect(form.getByRole("checkbox")).toHaveCount(0);
    await form.getByRole("button", { name: "Select", exact: true }).click();
    await expect(form.getByRole("textbox", { name: "Project location" })).toHaveValue("C:\\Fixture\\Avatar");
    await form.getByRole("button", { name: "Confirm" }).click();
    await expect.poll(() => page.evaluate(() => window.resourceRequests.find(request => request.method === "projects.register")?.params)).toEqual({
        source: { kind: "absolute", path: "C:\\Fixture\\Avatar" }, idempotencyKey: expect.any(String),
    });
});

test("a mixed package plan keeps intent order and leaves the default version, source and policy absent", async ({ page }) => {
    const project = "00000000-0000-4000-8000-000000000101";
    await page.goto(`/browser-harness.html?route=${encodeURIComponent("/projects/" + project)}&state=package-multiple`);
    await selectActionMenuItem(page.getByRole("button", { name: "More package actions" }), page.getByRole("menuitem", { name: "Custom package plan" }));
    const form = page.locator("md-dialog[open]").filter({ hasText: "Custom package plan" });
    await form.getByRole("combobox", { name: "Plan kind" }).click();
    await page.getByRole("option", { name: "Mixed package changes" }).click();
    await form.getByRole("textbox", { name: "Package ID" }).fill("com.example.new");
    await form.getByRole("button", { name: "Add package" }).click();
    await form.getByRole("combobox", { name: "Package action" }).click();
    await page.getByRole("option", { name: "Remove", exact: true }).click();
    await form.getByRole("textbox", { name: "Package ID" }).fill("com.example.avatar");
    await form.getByRole("button", { name: "Review package plan" }).click();
    await expect.poll(() => page.evaluate(() => window.packageRequests)).toEqual([{ method: "bulk", params: {
        projectId: project, expectedContentRevision: 2, intents: [{ kind: "install", packageId: "com.example.new" }, { kind: "remove", packageId: "com.example.avatar" }]
    } }]);
});

test("custom package install sends a range and an explicit stable-only override to Core", async ({ page }) => {
    const project = "00000000-0000-4000-8000-000000000101";
    await page.goto(`/browser-harness.html?route=${encodeURIComponent("/projects/" + project)}&state=package-multiple`);
    await selectActionMenuItem(page.getByRole("button", { name: "More package actions" }), page.getByRole("menuitem", { name: "Custom package plan" }));
    const form = page.locator("md-dialog[open]").filter({ hasText: "Custom package plan" });
    await form.getByRole("textbox", { name: "Package ID" }).fill("com.example.avatar");
    await form.getByRole("textbox", { name: "Version range" }).fill("^1.2.0");
    await form.getByRole("combobox", { name: "Prerelease policy" }).click();
    await page.getByRole("option", { name: "Stable versions only" }).click();
    await form.getByRole("button", { name: "Review package plan" }).click();
    await expect.poll(() => page.evaluate(() => window.packageRequests)).toEqual([{ method: "install", params: {
        projectId: project, expectedContentRevision: 2, packageId: "com.example.avatar", versionRange: "^1.2.0", includePrerelease: false
    } }]);
});

test("successful toolbar refresh ignores the search filter and stays silent", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fprojects&state=ready");
    await page.getByRole("searchbox", { name: "Search projects" }).fill("a search with no matching projects");
    await expect(page.getByText("No matching projects", { exact: true })).toBeVisible();
    const projectListReads = await page.evaluate(() => window.projectListReads);
    const refreshButton = page.getByRole("button", { name: "Refresh all projects", exact: true });
    await refreshButton.click();
    await expect.poll(() => page.evaluate(() => window.resourceRequests.filter((r) => r.method === "projects.refreshAll").map((r) => r.params)))
        .toEqual([{ idempotencyKey: expect.any(String) }]);
    await expect.poll(() => page.evaluate(() => window.projectListReads)).toBeGreaterThan(projectListReads);
    await expect(refreshButton).toBeEnabled();
    await expect(page.getByRole("region", { name: "Notifications", exact: true })).toBeHidden();
});

for (const failure of ["project", "discovery", "request"]) {
    test(`toolbar refresh shows a single failure message for a ${failure} failure`, async ({ page }) => {
        await page.goto(`/browser-harness.html?route=%2Fprojects&state=ready&projectRefreshFailure=${failure}`);
        await page.getByRole("button", { name: "Refresh all projects", exact: true }).click();
        const notification = page.getByRole("region", { name: "Notifications", exact: true });
        await expect(notification).toBeVisible();
        await expect(notification).toHaveAttribute("data-outcome", "error");
        await expect(notification).toHaveText("Refresh failed");
    });
}
