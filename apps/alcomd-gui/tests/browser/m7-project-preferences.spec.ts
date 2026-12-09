import { expect, test, type Page } from "@playwright/test";
import { selectActionMenuItem } from "./material-menu-actions";
import { expectRequestError } from "./request-error-assertions";

const PROJECT_ID = "00000000-0000-4000-8000-000000000101";
const OPERATION_ID = "00000000-0000-4000-8000-000000000105";

for (const width of [1180, 1280, 1440, 1600]) {
    test(`Projects grid keeps compact aligned cards with long names and scrollable rows at ${width}px`, async ({ page }, testInfo) => {
        await page.addInitScript(() => { Date.now = () => 1_700_000_120_000; });
        await page.setViewportSize({ width, height: width === 1180 ? 760 : 900 });
        await page.goto("/browser-harness.html?route=%2Fprojects&state=favorite-pages");
        await expect(page.getByRole("heading", { level: 1, name: "Projects", exact: true })).toBeVisible();
        if (await page.getByRole("button", { name: "List view", exact: true }).isVisible()) {
            await page.getByRole("button", { name: "List view", exact: true }).click();
        }
        const grid = page.locator(".projects-grid");
        await expect(grid.locator(".project-card")).toHaveCount(2);
        await page.screenshot({ path: testInfo.outputPath(`grid-sparse-${width}.png`), animations: "disabled" });
        const sparse = await grid.locator(".project-card").evaluateAll((cards) => cards.map((card) => card.getBoundingClientRect().height));
        expect(sparse.every((height) => height < 220)).toBe(true);

        await page.goto("/browser-harness.html?route=%2Fprojects&projectGrid=1");
        const cards = page.locator(".projects-grid .project-card");
        await expect(cards).toHaveCount(7);
        for (const button of await cards.first().locator(".project-row-actions--card > md-filled-button, .project-row-actions--card > md-filled-tonal-button").all()) {
            await expect(button).toHaveCSS("padding-inline-start", await button.getAttribute("has-icon") === null ? "24px" : "16px");
            await expect(button).toHaveCSS("padding-inline-end", "24px");
        }
        for (const appearance of ["light", "dark"]) {
            await page.evaluate((mode) => { document.documentElement.dataset.appearance = mode; }, appearance);
            await page.evaluate(() => document.fonts.ready);
            const geometry = await cards.evaluateAll((elements) => elements.map((card) => {
                const bounds = card.getBoundingClientRect();
                const footer = card.querySelector(".project-card-actions")!.getBoundingClientRect();
                return {
                    x: bounds.x, y: bounds.y, height: bounds.height, width: bounds.width,
                    footer: footer.y - bounds.y,
                    controlsInside: Array.from(card.querySelectorAll("md-icon-button, md-filled-button, md-filled-tonal-button, md-text-button")).every((control) => {
                        const box = control.getBoundingClientRect();
                        const inset = control.tagName === "MD-ICON-BUTTON" ? 7 : 15;
                        return box.left >= bounds.left + inset && box.right <= bounds.right - inset && box.top >= bounds.top + inset && box.bottom <= bounds.bottom - inset;
                    }),
                    actionRows: new Set(Array.from(card.querySelectorAll(".project-row-actions--card > md-filled-button, .project-row-actions--card > md-filled-tonal-button")).map((control) => control.getBoundingClientRect().y)).size,
                    contentFits: card.scrollWidth <= card.clientWidth,
                    titleHeight: card.querySelector("h2")!.getBoundingClientRect().height,
                    pathHeight: card.querySelector(".project-path")!.getBoundingClientRect().height
                };
            }));
            expect(geometry.every((card) => card.height < 220 && card.controlsInside && card.contentFits && card.actionRows === 1 && card.titleHeight === 24 && card.pathHeight === 20)).toBe(true);
            expect(new Set(geometry.map((card) => card.height)).size).toBe(1);
            expect(new Set(geometry.map((card) => card.footer)).size).toBe(1);
            expect(geometry.filter((card) => card.y === geometry[0]!.y)).toHaveLength(width === 1600 ? 3 : 2);
            expect(await grid.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
            await expect(cards.first().getByRole("button", { name: "Remove from favorites", exact: true })).toBeVisible();
            await expect(cards.getByRole("button", { name: "Manage", exact: true })).toHaveCount(7);
            await expect(cards.getByRole("button", { name: "Backups", exact: true })).toHaveCount(7);
            await expect(cards.getByRole("button", { name: "Open Unity", exact: true })).toHaveCount(7);
            await expect(cards.getByRole("button", { name: /^More actions for/ })).toHaveCount(7);
            await page.screenshot({ path: testInfo.outputPath(`grid-${width}-${appearance}.png`), animations: "disabled" });
        }
        const overflows = await grid.evaluate((element) => element.scrollHeight > element.clientHeight);
        await cards.last().scrollIntoViewIfNeeded();
        if (overflows) expect(await grid.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
        else expect(await grid.evaluate((element) => element.scrollTop)).toBe(0);
        const last = cards.last();
        const projectName = await last.getByRole("heading", { level: 2 }).innerText();
        const backup = last.getByRole("button", { name: "Backups", exact: true });
        await backup.click();
        await expect(page).toHaveURL(/\/projects$/);
        await expect(page.getByRole("dialog", { name: "Create backup", exact: true })).toBeVisible();
        await expect(page.locator("md-dialog[open]").locator("strong")).toHaveText(projectName);
        await page.keyboard.press("Escape");
        await expect(backup).toBeFocused();
    });
}

test("Projects grid retains shared launch, directory, copy review and removal cancellation", async ({ page }) => {
    await page.setViewportSize({ width: 1180, height: 760 });
    await page.goto("/browser-harness.html?route=%2Fprojects&projectGrid=1");
    await expect(page.getByRole("heading", { level: 1, name: "Projects", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "List view", exact: true }).click();
    const card = page.getByRole("article", { name: "Avatar Studio", exact: true });
    await card.getByRole("button", { name: "Open Unity", exact: true }).focus();
    await page.keyboard.press("Enter");
    await expect.poll(() => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch").length)).toBe(1);
    const more = card.getByRole("button", { name: "More actions for Avatar Studio", exact: true });
    const lifecycle = await card.locator("md-menu.project-actions-menu").evaluateHandle((element) => ({
        opened: new Promise<void>((resolve) => element.addEventListener("opened", () => resolve(), { once: true })),
        closed: new Promise<void>((resolve) => element.addEventListener("closed", () => resolve(), { once: true }))
    }));
    try {
        await more.click();
        await lifecycle.evaluate((events) => events.opened);
        await expect(card.getByRole("menuitem", { name: "Open Project Directory", exact: true })).toBeVisible();
        await expect(card.getByRole("menuitem", { name: "Copy Project", exact: true })).toBeVisible();
        await expect(card.getByRole("menuitem", { name: "Remove Project", exact: true })).toBeVisible();
        await page.keyboard.press("Escape");
        await lifecycle.evaluate((events) => events.closed);
    } finally {
        await lifecycle.dispose();
    }
    await expect(more).toBeFocused();
    await selectActionMenuItem(more, card.getByRole("menuitem", { name: "Open Project Directory", exact: true }));
    await expect.poll(() => page.evaluate(() => window.resourceRequests.filter((request) => request.method === "openProjectDirectory").length)).toBe(1);
    await selectActionMenuItem(more, card.getByRole("menuitem", { name: "Copy Project", exact: true }));
    const copy = page.locator("md-dialog[open]");
    await expect(page.getByRole("dialog", { name: "Copy project", exact: true })).toBeVisible();
    await copy.getByRole("button", { name: "Review copy", exact: true }).click();
    await expect(copy.getByRole("button", { name: "Start copy", exact: true })).toBeEnabled();
    await copy.getByRole("button", { name: "Back", exact: true }).click();
    await copy.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(page.locator("md-dialog[open]")).toHaveCount(0);
    await selectActionMenuItem(more, card.getByRole("menuitem", { name: "Remove Project", exact: true }));
    const removal = page.getByRole("dialog", { name: "Remove this project?", exact: true });
    await expect(removal).toBeVisible();
    await expect(page.locator("md-dialog[open]").getByRole("button", { name: "Remove from list", exact: true })).toBeEnabled();
    await page.locator("md-dialog[open]").getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(removal).toBeHidden();
    await expect(card).toBeVisible();
    await card.getByRole("button", { name: "Manage", exact: true }).focus();
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(new RegExp(`/projects/${PROJECT_ID}$`));
});

test("Projects grid keeps shared capability restrictions and missing-Editor handling", async ({ page }) => {
    await openHarness(page, "/projects", "capabilities-missing");
    await page.getByRole("button", { name: "List view", exact: true }).click();
    const card = page.locator(".project-card").first();
    await expect(card.getByRole("button", { name: "Open Unity", exact: true })).toBeDisabled();
    await expect(card.getByRole("button", { name: "Add to favorites", exact: true })).toBeDisabled();
    await expect(card.getByRole("button", { name: "Backups", exact: true })).toBeDisabled();
    await card.getByRole("button", { name: /^More actions for/ }).click();
    await expect(card.locator("md-menu-item").filter({ hasText: "Copy Project" })).toHaveJSProperty("disabled", true);
    await expect(card.locator("md-menu-item").filter({ hasText: "Remove Project" })).toHaveJSProperty("disabled", true);
    await page.keyboard.press("Escape");
    await openHarness(page, "/projects", "unity-zero");
    await expect(page.locator(".project-card").first()).toBeVisible();
    await page.locator(".project-card").first().getByRole("button", { name: "Open Unity", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Unity installation required", exact: true })).toBeVisible();
    await expect(page).toHaveURL(/\/projects$/);
    await page.locator("md-dialog[open]").getByRole("button", { name: "Migrate Project…", exact: true }).click();
    await expect(page).toHaveURL(new RegExp(`/projects/${PROJECT_ID}/unity\\?afterMigration=open$`));
    await expect(page.getByRole("heading", { name: "Project Unity", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "Open Unity", exact: true })).toBeDisabled();
    await expect(page.getByText(/No exact matching Unity installation was found/)).toHaveCount(0);
});

test("Projects view survives navigation, reload and reopening the page in both modes", async ({ page, context }) => {
    await openHarness(page, "/projects");
    await expect(page.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "List view", exact: true }).click();
    await expect(page.locator(".projects-grid")).toBeVisible();
    await page.locator("#primary-navigation md-list-item").filter({ hasText: "Resources" }).click();
    await expect(page.getByRole("heading", { name: "Resources", exact: true })).toBeVisible();
    await page.locator("#primary-navigation md-list-item").filter({ hasText: "Projects" }).click();
    await expect(page.locator(".projects-grid")).toBeVisible();
    await reloadProjectsHarness(page);
    await expect(page.locator(".projects-grid")).toBeVisible();

    const reopened = await context.newPage();
    await openHarness(reopened, "/projects");
    await expect(reopened.locator(".projects-grid")).toBeVisible();
    await reopened.getByRole("button", { name: "Grid view", exact: true }).click();
    await expect(reopened.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
    await reloadProjectsHarness(reopened);
    await expect(reopened.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
    await reopened.close();
    await reloadProjectsHarness(page);
    await expect(page.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
});

test("Projects view remains usable with invalid or unavailable local storage", async ({ page }) => {
    await openHarness(page, "/projects");
    await page.evaluate(() => localStorage.setItem("alcomd.gui.projects.view", "invalid"));
    await reloadProjectsHarness(page);
    await expect(page.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
    await page.addInitScript(() => {
        Object.defineProperty(window, "localStorage", { get() { throw new DOMException("Storage unavailable", "SecurityError"); } });
    });
    await reloadProjectsHarness(page);
    await expect(page.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "List view", exact: true }).click();
    await expect(page.locator(".projects-grid")).toBeVisible();
    await page.getByRole("button", { name: "Grid view", exact: true }).click();
    await expect(page.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
});

test("Favorite loads every page and remains globally first after secondary sorting", async ({ page }) => {
    await openHarness(page, "/projects", "favorite-pages");
    const rows = page.getByRole("row");
    await expect(rows.nth(1)).toContainText("Zulu Favorite");
    await expect(rows.nth(1).locator('md-icon[data-icon-name="star"]')).toHaveAttribute("data-filled", "true");
    await expect(rows.nth(2)).toContainText("Alpha");

    await page.getByRole("button", { name: "Project", exact: true }).click();
    await expect(rows.nth(1)).toContainText("Zulu Favorite");
    await page.getByRole("button", { name: "List view" }).click();
    await expect(page.locator(".project-card").first()).toContainText("Zulu Favorite");
});

test("Favorite mutation updates list and grid and exposes retryable errors", async ({ page }) => {
    await openHarness(page, "/projects");
    const toggle = page.getByRole("button", { name: "Add to favorites", exact: true });
    const icon = page.locator('.project-favorite-action md-icon[data-icon-name="star"]');
    await expect(icon).toHaveAttribute("data-filled", "false");
    const outlinePath = await icon.locator("svg path").getAttribute("d");
    expect(outlinePath).toBeTruthy();
    await toggle.click();
    await expect(page.getByRole("button", { name: "Remove from favorites" })).toBeVisible();
    await expect(icon).toHaveAttribute("data-filled", "true");
    await expect(icon.locator("svg path")).not.toHaveAttribute("d", outlinePath!);

    await page.getByRole("button", { name: "List view" }).click();
    await expect(page.locator(".project-card").getByRole("button", { name: "Remove from favorites" })).toBeVisible();
    await expect(icon).toHaveAttribute("data-filled", "true");
    await page.locator(".project-card").getByRole("button", { name: "Remove from favorites", exact: true }).click();
    await expect(icon).toHaveAttribute("data-filled", "false");
    await expect(icon.locator("svg path")).toHaveAttribute("d", outlinePath!);
    await page.getByRole("button", { name: "Grid view", exact: true }).click();
    await expect(icon).toHaveAttribute("data-filled", "false");

    await openHarness(page, "/projects", "favorite-error");
    await page.getByRole("button", { name: "Add to favorites", exact: true }).click();
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await expect(icon).toHaveAttribute("data-filled", "false");

    await openHarness(page, "/projects", "favorite-conflict");
    await page.getByRole("button", { name: "Add to favorites", exact: true }).click();
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await page.getByRole("button", { name: "Add to favorites", exact: true }).click();
    await expect(page.getByRole("button", { name: "Remove from favorites" })).toBeVisible();
});

test("Unity launch arguments are independent from the one-shot installation choice", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/unity`);
    const open = page.getByRole("button", { name: "Edit launch arguments", exact: true });
    const dialog = page.getByRole("dialog", { name: "Unity launch arguments", exact: true });
    await expect(page.getByLabel("Argument 1", { exact: true })).toBeHidden();
    await open.click();
    await expect(dialog).toBeVisible();
    await expect(page.getByLabel("Argument 1", { exact: true })).toHaveValue("-logFile");
    await page.getByRole("combobox", { name: "Launch arguments", exact: true }).click();
    await page.getByRole("option", { name: "Use global defaults", exact: true }).click();
    await page.getByRole("button", { name: "Save launch arguments", exact: true }).click();
    await expect(dialog).toBeHidden();
    // Clearing closes the editor and refreshes the authoritative page. Wait for
    // that refresh before opening a new draft, which belongs to the new snapshot.
    await expect(page.locator('.page-header [data-icon-name="refresh"]')).toHaveCount(0);
    await expect(page.getByText("Arguments", { exact: true }).locator("..")).toContainText("Use global defaults");
    await open.click();
    await expect(dialog).toBeVisible();
    await expect(page.getByText("No additional arguments.", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect(page.getByText("Exact installations").locator("..")).toContainText("1");
});

test("Unity launch arguments discard drafts on Cancel and Escape", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/unity`);
    const open = page.getByRole("button", { name: "Edit launch arguments", exact: true });
    const dialog = page.getByRole("dialog", { name: "Unity launch arguments", exact: true });
    await open.click();
    await expect(dialog).toBeVisible();
    await page.getByLabel("Argument 1", { exact: true }).fill("-draft-not-saved");
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toBeHidden();
    await open.click();
    await expect(page.getByLabel("Argument 1", { exact: true })).toHaveValue("-logFile");
    await page.getByLabel("Argument 1", { exact: true }).fill("-second-draft");
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await open.click();
    await expect(page.getByLabel("Argument 1", { exact: true })).toHaveValue("-logFile");
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
});

test("Unity exact launch handles zero, one, and multiple matching installations", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/unity`, "unity-automatic");
    await launch(page);
    await expect.poll(() => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch").length)).toBe(1);
    await expect(page.getByText("Unity launch opening.")).toHaveCount(0);

    await openHarness(page, `/projects/${PROJECT_ID}/unity`, "unity-zero");
    await expect(page.getByRole("button", { name: "Open Unity", exact: true })).toBeDisabled();
    await expect(page.getByText("No exact matching Unity installation was found.", { exact: false })).toHaveCount(0);
    expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch"))).toHaveLength(0);

    await openHarness(page, `/projects/${PROJECT_ID}/unity`, "unity-multiple");
    const chooser = page.getByRole("combobox", { name: "Unity installation for this launch" });
    await expect(chooser).toBeVisible();
    await chooser.click();
    await page.getByRole("option", { name: "Unity 2022.3.22f1 · x86_64" }).nth(1).click();
    await launch(page);
    await expect.poll(() => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch").length)).toBe(1);
    await expect(page.getByText("Unity launch opening.")).toHaveCount(0);
});

test("Project workspace Open Unity uses the exact 0/1/many flow", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/packages`);
    await page.getByRole("navigation", { name: "Project actions" }).getByRole("button", { name: "Open Unity" }).click();
    await expect.poll(() => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch").length)).toBe(1);

    await openHarness(page, `/projects/${PROJECT_ID}/packages`, "unity-zero");
    await page.getByRole("navigation", { name: "Project actions" }).getByRole("button", { name: "Open Unity" }).click();
    const missing = page.locator("md-dialog[open]");
    await expect(missing).toContainText("No exact matching Unity installation was found.");
    await missing.getByRole("button", { name: "Migrate Project…" }).click();
    await expect(page).toHaveURL(new RegExp(`/projects/${PROJECT_ID}/unity\\?afterMigration=open$`));

    await openHarness(page, `/projects/${PROJECT_ID}/packages`, "unity-multiple");
    await page.getByRole("navigation", { name: "Project actions" }).getByRole("button", { name: "Open Unity" }).click();
    const chooser = page.locator("md-dialog[open]");
    await chooser.getByRole("combobox", { name: "Unity installation for this launch" }).click();
    await page.getByRole("option", { name: "Unity 2022.3.22f1 · x86_64" }).nth(1).click();
    await chooser.getByRole("button", { name: "Open Unity" }).click();
    await expect.poll(() => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch").length)).toBe(1);
});

for (const [view, version] of [["list", "2022.3.22f1"], ["grid", "2022.3.22f1"], ["list", "6000.0.67f1"]] as const) {
    test(`Projects ${view} Open Unity ${version} launches directly or asks in place without routing to Project Unity`, async ({ page }) => {
        const openProjects = async (state: string) => {
            await openHarness(page, "/projects", state + (version === "6000.0.67f1" ? "&existingUnity6" : ""));
            await expect(page.getByRole("heading", { name: "Projects", exact: true })).toBeVisible();
            const switchView = page.getByRole("button", { name: view === "grid" ? "List view" : "Grid view", exact: true });
            if (await switchView.isVisible()) await switchView.click();
            return page.locator(view === "grid" ? ".project-card" : ".projects-list tbody tr").first().getByRole("button", { name: "Open Unity", exact: true });
        };
        const launches = () => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch"));
        const single = await openProjects("unity-automatic");
        await single.click({ clickCount: 2 });
        await expect.poll(() => launches()).toHaveLength(1);
        expect(await launches()).toEqual([{ method: "unity.launch", params: { projectId: PROJECT_ID, installationId: "00000000-0000-4000-8000-000000000103", expectedProjectRevision: 2 } }]);
        await expect(page).toHaveURL(/\/projects$/);

        const missing = await openProjects("unity-zero");
        await missing.click();
        await expect(page.getByRole("dialog", { name: "Unity installation required", exact: true })).toBeVisible();
        await expect(page.locator("md-dialog[open]")).toContainText("Unity " + version);
        expect(await launches()).toEqual([]);
        expect(await page.evaluate(() => window.unityRequests.some((request) => request.method === "projects.planUnityMigration"))).toBe(false);
        await expect(page).toHaveURL(/\/projects$/);
        await page.locator("md-dialog[open]").getByRole("button", { name: "Cancel", exact: true }).click();
        await expect(missing).toBeFocused();

        const multiple = await openProjects("unity-multiple");
        await multiple.click();
        const chooser = page.locator("md-dialog[open]");
        await expect(page.getByRole("dialog", { name: "Choose Unity for this launch", exact: true })).toBeVisible();
        expect(await launches()).toEqual([]);
        const confirm = chooser.getByRole("button", { name: "Open Unity", exact: true });
        await expect(confirm).toBeDisabled();
        const select = chooser.locator("md-filled-select");
        const lifecycle = await select.evaluateHandle((control) => ({
            opened: new Promise<void>((resolve) => control.addEventListener("opened", () => resolve(), { once: true }))
        }));
        try {
            await chooser.getByRole("combobox", { name: "Unity installation for this launch", exact: true }).click();
            await lifecycle.evaluate((events) => events.opened);
            await page.getByRole("option", { name: /<private-editor-two>/ }).click();
        } finally {
            await lifecycle.dispose();
        }
        const installationId = "00000000-0000-4000-8000-000000000111";
        await expect(select).toHaveJSProperty("value", installationId);
        await confirm.click({ clickCount: 2 });
        await expect(page.getByRole("dialog", { name: "Choose Unity for this launch", exact: true })).toBeHidden();
        expect(await launches()).toEqual([{ method: "unity.launch", params: { projectId: PROJECT_ID, installationId, expectedProjectRevision: 2 } }]);
        await expect(page).toHaveURL(/\/projects$/);
        await expect(multiple).toBeFocused();
        await multiple.click();
        await expect(chooser.getByRole("combobox", { name: "Unity installation for this launch", exact: true })).toContainText("Choose an installation");
        await expect(chooser.getByRole("button", { name: "Open Unity", exact: true })).toBeDisabled();
        await page.keyboard.press("Escape");
        await expect(multiple).toBeFocused();
        expect(await launches()).toHaveLength(1);
    });
}

test("Open Unity keeps chooser failures in place and preflight failures in the shared outlet", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fprojects&state=unity-multiple&unityLaunchError=1");
    await page.locator(".project-row-actions").first().getByRole("button", { name: "Open Unity", exact: true }).click();
    const chooser = page.locator("md-dialog[open]");
    await chooser.getByRole("combobox", { name: "Unity installation for this launch", exact: true }).click();
    await page.getByRole("option", { name: /<private-editor-two>/ }).click();
    await chooser.getByRole("button", { name: "Open Unity", exact: true }).click();
    await expect(page.locator(".reminder-floating")).toHaveCount(0);
    await expect(chooser.getByRole("alert")).toHaveCount(1);
    await expectRequestError(page.getByRole("alert"), "unity_launch_failed");
    await expect(chooser.getByRole("button", { name: "Open Unity", exact: true })).toBeEnabled();
    await expect(page).toHaveURL(/\/projects$/);
    await chooser.getByRole("button", { name: "Cancel", exact: true }).click();
    await page.goto("/browser-harness.html?route=%2Fprojects&state=ready&unityOptionsError=1");
    await page.locator(".project-row-actions").first().getByRole("button", { name: "Open Unity", exact: true }).click();
    await expect(page.locator(".reminder-floating")).toHaveCount(0);
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await expect(page.locator("md-dialog[open]")).toHaveCount(0);
    expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method !== "unity.launchOptions"))).toEqual([]);
    await expect(page.getByRole("region", { name: "Notifications", exact: true })).toContainText("Could not complete: Open Unity");
    await expect(page).toHaveURL(/\/projects$/);
});

test("Project workspace launch split menu retains launch arguments, backup navigation and focus", async ({ page }, testInfo) => {
    await openHarness(page, `/projects/${PROJECT_ID}/packages`);
    const group = page.getByRole("group", { name: "Open Unity", exact: true });
    const primary = group.getByRole("button", { name: "Open Unity", exact: true });
    const arrow = group.getByRole("button", { name: /^More actions for/ });
    const primaryBox = await group.locator(".alcomd-split-button-primary").boundingBox();
    const arrowBox = await group.locator(".alcomd-split-button-menu").boundingBox();
    expect(primaryBox).not.toBeNull(); expect(arrowBox).not.toBeNull();
    expect(arrowBox!.x - primaryBox!.x - primaryBox!.width).toBeCloseTo(2, 1);
    await expect(group.locator(".alcomd-split-button-primary")).toHaveCSS("border-start-end-radius", "8px");
    await expect(group.locator(".alcomd-split-button-menu")).toHaveCSS("border-start-start-radius", "8px");
    expect(arrowBox!.height).toBe(primaryBox!.height);
    await arrow.click();
    await expect(page.getByRole("menuitem")).toHaveCount(6);
    await expect(page.getByRole("menuitem", { name: "Open Project Directory", exact: true })).toBeVisible();
    await expect(group.locator("md-menu .menu.open")).not.toHaveClass(/animating/);
    await page.screenshot({ path: testInfo.outputPath("project-launch-menu.png"), fullPage: false });
    await page.getByRole("menuitem", { name: "Edit launch arguments", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Unity launch arguments", exact: true })).toBeVisible();
    await expect(page.getByRole("menu")).toBeHidden();
    await expect(page.getByLabel("Argument 1", { exact: true })).toHaveValue("-logFile");
    await page.getByLabel("Argument 1", { exact: true }).fill("-discard-this-draft");
    await page.keyboard.press("Escape");
    await expect(arrow).toBeFocused();
    await selectActionMenuItem(arrow, page.getByRole("menuitem", { name: "Edit launch arguments", exact: true }));
    await expect(page.getByLabel("Argument 1", { exact: true })).toHaveValue("-logFile");
    await page.getByLabel("Argument 1", { exact: true }).fill("-saved-from-workspace");
    await page.getByRole("button", { name: "Save launch arguments", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.projectLaunchConfig.set").length)).toBe(1);
    await expect(arrow).toBeFocused();
    await selectActionMenuItem(arrow, page.getByRole("menuitem", { name: "Edit launch arguments", exact: true }));
    await expect(page.getByLabel("Argument 1", { exact: true })).toHaveValue("-saved-from-workspace");
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await selectActionMenuItem(arrow, page.getByRole("menuitem", { name: "Backups", exact: true }));
    await expect(page).toHaveURL(new RegExp(`/projects/${PROJECT_ID}/packages$`));
    await expect(page.getByRole("dialog", { name: "Create backup", exact: true })).toBeVisible();
});

test("Project workspace split button keeps unavailable launch and maintenance actions disabled", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/packages`, "capabilities-missing");
    const group = page.getByRole("group", { name: "Open Unity", exact: true });
    await expect(group.getByRole("button", { name: "Open Unity", exact: true })).toBeDisabled();
    const lifecycle = await group.locator(".alcomd-split-button-options").evaluateHandle((element) => ({
        opened: new Promise<void>((resolve) => element.addEventListener("opened", () => resolve(), { once: true })),
        closed: new Promise<void>((resolve) => element.addEventListener("closed", () => resolve(), { once: true }))
    }));
    try {
        await group.getByRole("button", { name: /^More actions for/ }).click();
        await lifecycle.evaluate((events) => events.opened);
        await expect(page.locator("md-menu-item").filter({ hasText: "Edit launch arguments" })).toHaveJSProperty("disabled", true);
        await expect(page.locator("md-menu-item").filter({ hasText: "Copy Project" })).toHaveJSProperty("disabled", true);
        await page.keyboard.press("Escape");
        await lifecycle.evaluate((events) => events.closed);
    } finally {
        await lifecycle.dispose();
    }
    await expect(group.getByRole("button", { name: /^More actions for/ })).toBeFocused();
});

test("Project workspace Unity version selector creates one reviewed migration Operation", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/packages`, "unity-migration");
    const selector = page.getByRole("navigation", { name: "Project actions" }).getByRole("combobox", { name: "Unity version" });
    await selector.click();
    await page.getByRole("option", { name: "Unity 2022.3.23f1" }).click();
    const review = page.locator("md-dialog[open]");
    await expect(review).toContainText("2022.3.22f1");
    await expect(review).toContainText("2022.3.23f1");
    await review.getByRole("button", { name: "Apply reviewed plan" }).click();
    await expect(page.locator('md-dialog[open][data-aria-label="Unity migration"]').getByRole("status")).toContainText("succeeded");
    await expect(page).toHaveURL(new RegExp(`/projects/${PROJECT_ID}/packages$`));
});

for (const retry of [false, true]) {
    test(retry ? "Unity 6 migration reviews the retained copy after failure" : "Unity 6 migration defaults to a copy and replans against its new project ID", async ({ page }) => {
        await openHarness(page, `/projects/${PROJECT_ID}/packages`, "unity-migration&unity6=1&windows-paths=1" + (retry ? "&migration-fails-once=1" : ""));
        await page.getByRole("navigation", { name: "Project actions" }).getByRole("combobox", { name: "Unity version" }).click();
        await page.getByRole("option", { name: "Unity 6000.0.67f1" }).click();
        const dialog = page.locator("md-dialog[open]").filter({ hasText: "Review Unity migration" });
        await expect(dialog).toContainText("3.11.0-beta.1");
        await expect(dialog.getByRole("combobox", { name: "Migration target" })).toContainText("Migrate a copy");
        await expect(dialog).toContainText("C:\\Projects\\Sample-Unity6");
        await expect(dialog).toContainText("After uploading this avatar or world with Unity 6");
        await dialog.getByRole("button", { name: "Review copy" }).click();
        await dialog.getByRole("button", { name: "Copy project" }).click();
        await dialog.getByRole("button", { name: "Review migration" }).click();
        await expect.poll(() => page.evaluate(() => window.unityRequests
            .filter((r) => r.method === "projects.planUnityMigration").at(-1)?.params))
            .toMatchObject({ projectId: "00000000-0000-4000-8000-000000000061" });
        await dialog.getByRole("button", { name: "Apply reviewed plan" }).click();
        if (retry) {
            await expect(dialog.getByRole("alert")).toContainText("Operation failed");
            await dialog.getByRole("button", { name: "Review migration" }).click();
            await dialog.getByRole("button", { name: "Apply reviewed plan" }).click();
        }
        await expect(dialog).toContainText("Complete the VRChat SDK Upgrade Wizard in Unity.");
        expect(await page.evaluate(() => window.h3Requests.filter((r) => r.method === "projects.planCopy"))).toHaveLength(1);
        const requests = await page.evaluate(() => window.unityRequests.map(({ method, params }) => ({ method, ...params as { projectId?: string; planId?: string; copyOperationId?: string } })));
        const applied = requests.filter((r) => r.method === "projects.applyUnityMigration");
        const copyPlans = requests.filter((r) => r.method === "projects.planUnityMigration" && r.projectId === "00000000-0000-4000-8000-000000000061");
        expect(applied).toEqual(copyPlans.map((r) => ({
            method: "projects.applyUnityMigration",
            planId: r.planId,
            copyOperationId: "00000000-0000-4000-8000-000000000062"
        })));
    });
}

test("Unity 6 migration in place confirms the original directory and does not copy", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/unity`, "unity-migration&unity6=1&windows-paths=1");
    await page.getByRole("combobox", { name: "Target Unity version" }).click();
    await page.getByRole("option", { name: "6000.0.67f1", exact: true }).click();
    await page.getByRole("button", { name: "Review migration" }).click();
    const dialog = page.locator("md-dialog[open]").filter({ hasText: "Review Unity migration" });
    await dialog.getByRole("combobox", { name: "Migration target" }).click();
    await dialog.getByRole("option", { name: "Upgrade in place" }).click();
    await expect(dialog).toContainText("Back up this project before upgrading in place.");
    await expect(dialog).toContainText("3.11.0-beta.1");
    await expect(dialog.locator("dd").nth(1)).toHaveText("C:\\Projects\\Sample");
    await dialog.getByRole("button", { name: "Apply reviewed plan" }).click();
    await expect(dialog).toContainText("Complete the VRChat SDK Upgrade Wizard in Unity.");
    expect(await page.evaluate(() => window.h3Requests.filter((r) => r.method === "projects.planCopy"))).toEqual([]);
    expect(await page.evaluate(() => window.unityRequests.filter((r) => r.method === "projects.applyUnityMigration"))).toEqual([
        { method: "projects.applyUnityMigration", params: { planId: expect.any(String), inPlace: true } }
    ]);
});

test("Open Unity migration composition revalidates options before the exact launch", async ({ page }) => {
    await openHarness(page, `/projects/${PROJECT_ID}/unity?afterMigration=open`, "unity-migration");
    const selector = page.getByRole("combobox", { name: "Target Unity version" });
    await selector.click();
    await page.getByRole("option", { name: "2022.3.23f1", exact: true }).click();
    await page.getByRole("button", { name: "Review migration" }).click();
    const review = page.locator("md-dialog[open]");
    await review.getByRole("button", { name: "Apply reviewed plan" }).click();
    await expect.poll(() => page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch").length)).toBe(1);
    await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);
    await expect(page.getByText("Migration completed. Unity launch opening.")).toHaveCount(0);
});

async function launch(page: Page) {
    await page.getByRole("button", { name: "Open Unity" }).click();
}

async function openHarness(page: Page, route: string, state = "ready") {
    await page.goto(`/browser-harness.html?route=${encodeURIComponent(route)}&state=${state}`);
}

async function reloadProjectsHarness(page: Page) {
    // The fixture replaces its URL with the app route; restore its entry before a real reload.
    await page.evaluate(() => history.replaceState(null, "", "/browser-harness.html?route=%2Fprojects&state=ready"));
    await page.reload();
}
