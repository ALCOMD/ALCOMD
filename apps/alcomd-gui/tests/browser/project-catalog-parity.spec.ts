import { expect, test } from "@playwright/test";
import { selectActionMenuItem } from "./material-menu-actions";

test("registering relative to the default directory sends the original source and key", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects");
    await selectActionMenuItem(page.getByRole("button", { name: "More project creation options" }), page.getByRole("menuitem", { name: "Add existing project" }));
    const form = page.locator("md-dialog[open]").filter({ hasText: "Register this project?" });
    await form.getByRole("checkbox", { name: "Relative to default project directory" }).check();
    await form.getByRole("textbox", { name: "Project location" }).fill("Group/Example");
    await form.getByRole("button", { name: "Confirm" }).click();
    await expect.poll(() => page.evaluate(() => window.resourceRequests.find(request => request.method === "projects.register")?.params)).toEqual({
        source: { kind: "default", relativePath: "Group/Example" }, idempotencyKey: expect.any(String),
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
        projectId: project, expectedRevision: 2, intents: [{ kind: "install", packageId: "com.example.new" }, { kind: "remove", packageId: "com.example.avatar" }]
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
        projectId: project, expectedRevision: 2, packageId: "com.example.avatar", versionRange: "^1.2.0", includePrerelease: false
    } }]);
});

test("toolbar refresh ignores the search filter and presents the partial result", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fprojects&state=ready&projectsRefreshIncomplete=1");
    await page.getByRole("searchbox", { name: "Search projects" }).fill("a search with no matching projects");
    await expect(page.getByText("No matching projects", { exact: true })).toBeVisible();
    const projectListReads = await page.evaluate(() => window.projectListReads);
    await page.getByRole("button", { name: "Refresh all projects", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.resourceRequests.filter((r) => r.method === "projects.refreshAll").map((r) => r.params)))
        .toEqual([{ idempotencyKey: expect.any(String) }]);
    await expect.poll(() => page.evaluate(() => window.projectListReads)).toBeGreaterThan(projectListReads);
    const notifications = page.getByRole("region", { name: "Notifications", exact: true });
    await expect(notifications).toContainText("1 updated · 2 unchanged · 1 failed · 1 registered");
    await expect(notifications).toContainText("The default project directory could not be fully scanned.");
});
