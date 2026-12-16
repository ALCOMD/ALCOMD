import { selectSettingsSection } from "./settings-sections";
import { expect, test, type Page } from "@playwright/test";

test.use({ viewport: { width: 1440, height: 900 } });

// Every production DesktopList caller, including the shared UtilityTable callers.
const listRoutes = [
    ["Projects", "/projects", "ready"],
    ["Packages", "/projects/00000000-0000-4000-8000-000000000101/packages", "package-multiple"],
    ["Repositories", "/resources/repositories", "ready"],
    ["Repository packages", "/resources/repositories/00000000-0000-4000-8000-000000000102", "ready"],
    ["User Packages", "/resources/user-packages", "package-user-source"],
    ["Templates", "/resources/templates", "ready"],
    ["Unity installations", "/settings", "ready"],
    ["Tasks", "/operations", "ready"],
    ["Logs", "/logs", "ready"]
] as const;

for (const width of [1280, 1440]) {
    test(`all shared list pages keep long text and controls on their existing lines at ${width}px`, async ({ page }) => {
        test.setTimeout(60_000);
        await page.setViewportSize({ width, height: 900 });
        for (const [label, route, state] of listRoutes) {
            await test.step(`${label} ${route}`, async () => {
                await page.goto(`/browser-harness.html?route=${encodeURIComponent(route)}&state=${state}`);
                await page.mouse.move(0, 0);
                if (route === "/settings") await selectSettingsSection(page, "associations");
                if (route === "/logs") await page.evaluate(() => window.fixtureLogs.replace([{
                    sequence: 1, actor: "CLI", entryId: "11111111-1111-4111-8111-111111111111",
                    principalId: "builtin:local-owner", source: "core_execution",
                    executionId: "22222222-2222-4222-8222-222222222222", occurredAtMs: 1793937600000,
                    action: "projects.register", step: "inspect_project", outcome: "succeeded",
                    target: { kind: "project", name: "Long project name ".repeat(15), path: "C:\\Fixture\\" + "长路径".repeat(100) }
                }]));
                const table = page.getByRole("table", { name: label, exact: true });
                await expect(table.locator("tbody tr").first()).toBeVisible();
                const viewport = table.locator("xpath=ancestor::div[contains(concat(' ', normalize-space(@class), ' '), ' desktop-list-viewport ')][1]");
                await viewport.scrollIntoViewIfNeeded();
                for (const corner of ["top-left", "top-right", "bottom-left", "bottom-right"]) {
                    await expect(viewport).toHaveCSS(`border-${corner}-radius`, "16px");
                }
                expect(await viewport.evaluate((element) => {
                    const box = element.getBoundingClientRect();
                    const atCorner = document.elementFromPoint(box.left + 1, box.top + 1);
                    const atHeader = document.elementFromPoint(box.left + 24, box.top + 3);
                    return atCorner !== null && !element.contains(atCorner) && atHeader !== null && element.contains(atHeader);
                })).toBe(true);
                if (route === "/logs") {
                    await expect(table.locator("tbody td[data-cell-flow='wrap']")).toHaveCount(5);
                    expect(await page.locator("html").evaluate((element) => element.scrollWidth > innerWidth)).toBe(false);
                    expect((await table.locator("tbody tr").boundingBox())!.height).toBeGreaterThan(40);
                    return;
                }
                await page.evaluate(() => document.fonts.ready);
                const cards = await table.evaluate((element) => {
                    const rows = Array.from(element.querySelectorAll("tr"));
                    const cells = Array.from(element.querySelectorAll("th, td"));
                    return {
                        rowGaps: rows.slice(1).map((row, index) => row.getBoundingClientRect().top - rows[index]!.getBoundingClientRect().bottom),
                        backgrounds: cells.map((cell) => getComputedStyle(cell).backgroundColor),
                        borders: cells.map((cell) => getComputedStyle(cell).borderBottomWidth),
                        headers: Array.from(element.querySelectorAll("thead th")).map((cell) => {
                            const style = getComputedStyle(cell);
                            const label = cell.querySelector("md-text-button");
                            const labelStyle = label === null ? style : getComputedStyle(label);
                            return {
                                height: cell.getBoundingClientRect().height,
                                fontSize: style.fontSize, lineHeight: style.lineHeight, fontWeight: style.fontWeight,
                                labelSize: labelStyle.fontSize, labelLineHeight: labelStyle.lineHeight, labelWeight: labelStyle.fontWeight
                            };
                        }),
                        corners: rows.map((row) => [
                            getComputedStyle(row.firstElementChild!).borderTopLeftRadius,
                            getComputedStyle(row.firstElementChild!).borderBottomLeftRadius,
                            getComputedStyle(row.lastElementChild!).borderTopRightRadius,
                            getComputedStyle(row.lastElementChild!).borderBottomRightRadius
                        ])
                    };
                });
                expect(cards.rowGaps.every((gap) => Math.abs(gap - 2) <= 1)).toBe(true);
                expect(new Set(cards.backgrounds).size).toBe(1);
                expect(cards.borders.every((border) => border === "0px")).toBe(true);
                // Selection controls retain their existing 48px target; plain headers are 40px.
                expect(new Set(cards.headers.map((header) => header.height)).size).toBe(1);
                expect(cards.headers[0]!.height).toBeGreaterThanOrEqual(40);
                expect(cards.headers.map(({ height: _height, ...typography }) => typography)).toEqual(cards.headers.map(() => ({
                    fontSize: "14px", lineHeight: "20px", fontWeight: "500",
                    labelSize: "14px", labelLineHeight: "20px", labelWeight: "500"
                })));
                expect(cards.corners).toEqual(cards.corners.map((_, index) => [
                    index === 0 ? "16px" : "8px",
                    index === cards.corners.length - 1 ? "16px" : "8px",
                    index === 0 ? "16px" : "8px",
                    index === cards.corners.length - 1 ? "16px" : "8px"
                ]));
                const result = await table.evaluate((element) => {
                    const rows = Array.from(element.querySelectorAll("tbody tr"));
                    const heights = rows.map((row) => row.getBoundingClientRect().height);
                    const probeNodes: Text[] = [];
                    for (const cell of element.querySelectorAll("tbody td[data-cell-flow='truncate']")) {
                        const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
                        while (walker.nextNode()) {
                            const node = walker.currentNode as Text;
                            const parent = node.parentElement;
                            if (!node.textContent?.trim() || parent === null) continue;
                            const control = parent.closest("button, input, select, md-menu, md-text-button, md-filled-button, md-filled-tonal-button, md-outlined-button, md-icon-button, md-checkbox, md-icon, .material-toggle, .visually-hidden");
                            if (control !== null && !control.classList.contains("repository-package-name")) continue;
                            node.textContent += " Long label 中文路径 C:/Projects/very-long-folder/package-without-breaks\n".repeat(8);
                            probeNodes.push(node);
                            break;
                        }
                    }
                    const wrappedText = probeNodes.filter((node) => {
                        const range = document.createRange();
                        range.selectNodeContents(node);
                        return new Set(Array.from(range.getClientRects(), (rect) => Math.round(rect.top))).size > 1;
                    }).length;
                    const wrappingContainers = Array.from(element.querySelectorAll("th, th *, tbody td[data-cell-flow='truncate'], tbody td[data-cell-flow='truncate'] *")).filter((node) => {
                        if (node.closest("md-menu, svg") !== null) return false;
                        const style = getComputedStyle(node);
                        return style.whiteSpace !== "nowrap" || ((style.display === "flex" || style.display === "inline-flex") && style.flexWrap !== "nowrap");
                    }).map((node) => node.tagName + "." + node.className);
                    const clippedControls = Array.from(element.querySelectorAll("tbody :is(md-text-button, md-filled-button, md-filled-tonal-button, md-outlined-button, md-icon-button, md-checkbox)")).filter((control) => {
                        if (control.closest("md-menu") !== null || control.getClientRects().length === 0) return false;
                        const cell = control.closest("td")!;
                        const controlBox = control.getBoundingClientRect();
                        const cellBox = cell.getBoundingClientRect();
                        return controlBox.left < cellBox.left - 1 || controlBox.right > cellBox.right + 1;
                    }).map((control) => control.getAttribute("aria-label") ?? control.textContent?.trim());
                    return {
                        probes: probeNodes.length,
                        wrappedText,
                        wrappingContainers,
                        clippedControls,
                        rowHeightChanges: rows.map((row, index) => Math.abs(row.getBoundingClientRect().height - heights[index]!)),
                        pageOverflows: document.documentElement.scrollWidth > window.innerWidth,
                        defaults: Array.from(element.querySelectorAll("tbody td:not(.projects-column-actions)"), (cell) => cell.getAttribute("data-cell-flow"))
                    };
                });
                expect(result.probes).toBeGreaterThan(0);
                expect(result.defaults.every((flow) => flow === "truncate")).toBe(true);
                await expect(table.locator("tbody td[data-cell-flow='wrap']")).toHaveCount(route === "/projects" ? await table.locator("tbody tr").count() : 0);
                expect(result.wrappedText).toBe(0);
                expect(result.wrappingContainers).toEqual([]);
                expect(result.clippedControls).toEqual([]);
                expect(result.rowHeightChanges.every((change) => change <= 1)).toBe(true);
                expect(result.pageOverflows).toBe(false);
            });
        }
    });
}

test("card surfaces share one 28px shape across workspaces", async ({ page }) => {
    test.setTimeout(60_000);
    const filterBarStyle = () => page.locator(".alcomd-filter-bar").evaluate((element) => {
        const style = getComputedStyle(element);
        const select = element.querySelector("md-filled-select")!;
        const selectedText = select.shadowRoot!.querySelector("#label")!;
        const status = element.querySelector(".alcomd-filter-bar-status")!;
        return {
            height: element.getBoundingClientRect().height,
            gap: style.gap,
            padding: style.padding,
            radius: style.borderRadius,
            background: style.backgroundColor,
            font: style.fontSize,
            selectWidth: select.getBoundingClientRect().width,
            selectHeight: select.getBoundingClientRect().height,
            selectFont: getComputedStyle(selectedText).fontSize,
            statusFont: getComputedStyle(status).fontSize
        };
    });
    await openHarness(page, "/projects");
    await expect(page.locator(".main-content")).toHaveCSS("border-radius", "28px");
    await expect(page.locator(".projects-content .desktop-list-viewport")).toHaveCSS("border-radius", "16px");
    await page.getByRole("button", { name: "List view", exact: true }).click();
    await expect(page.locator(".projects-secondary-toolbar")).toHaveCSS("border-radius", "28px");
    await expect(page.locator(".project-card").first()).toHaveCSS("border-radius", "28px");
    const cases = [
        ["/settings", ".settings-section"],
        ["/extensions", ".extension-list"],
        ["/about", ".notice-card"],
        ["/logs", ".operation-log-filters"],
        ["/extensions/com.vrclearn.discord/ui/main", ".extension-page-section"],
        ["/extensions/org.example.mcp-inspector/ui/main", ".extension-page-section"],
        ["/projects/00000000-0000-4000-8000-000000000101/packages", ".package-workspace-toolbar"]
    ] as const;
    for (const mode of ["light", "dark"]) {
        await openHarness(page, "/projects");
        if (await page.getByRole("button", { name: "List view", exact: true }).isVisible()) {
            await page.getByRole("button", { name: "List view", exact: true }).click();
        }
        await page.evaluate((value) => { document.documentElement.dataset.appearance = value; }, mode);
        const sharedFilterStyle = await filterBarStyle();
        expect(sharedFilterStyle).toMatchObject({ height: 56, gap: "8px", padding: "8px 12px", font: "14px", selectWidth: 200, selectHeight: 40, selectFont: "14px", statusFont: "14px" });
        for (const [route, selector] of cases) {
            await openHarness(page, route);
            await page.evaluate((value) => { document.documentElement.dataset.appearance = value; }, mode);
            await expect(page.locator(".main-content")).toHaveCSS("border-radius", "28px");
            for (const part of selector.split(", ")) {
                const surfaces = page.locator(part);
                await expect(surfaces.first()).toBeVisible();
                for (const surface of await surfaces.all()) await expect(surface).toHaveCSS("border-radius", "28px");
            }
            if (route === "/logs") {
                const filters = page.getByRole("group", { name: "Log filters", exact: true });
                await expect(filters.locator("md-filled-select")).toHaveCount(5);
                for (const name of ["Initiator", "Status", "Operation type", "Record source", "Extension"]) {
                    await expect(filters.getByRole("combobox", { name, exact: true })).toBeVisible();
                }
            }
            if (route === "/about") {
                // These are transparent definition rows with divider lines, not card surfaces.
                for (const row of await page.locator(".detail-grid > div").all()) {
                    await expect(row).toHaveCSS("border-radius", "0px");
                    await expect(row).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
                }
            }
        }
    }
    await page.goto("/browser-harness.html?route=%2Foperations&state=empty");
    await expect(page.locator(".route-state")).toHaveCSS("border-radius", "28px");
});

test("Resources sections and detail return controls work through ordinary clicks", async ({ page }) => {
    await openHarness(page, "/projects");
    await navigationItem(page, "Resources").click();
    await expectHeading(page, "Resources");
    const resources = page.getByRole("navigation", { name: "Resources", exact: true });
    await expect(resources.getByRole("button", { name: "Repositories", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByRole("table", { name: "Repositories", exact: true }).getByRole("columnheader")).toHaveText(["Enabled", "Repository", "Source", "Actions"]);
    const repositoryActions = page.getByRole("table", { name: "Repositories", exact: true }).locator("md-icon-button");
    for (const name of ["package_2", "edit", "cancel"]) {
        await expect(repositoryActions.filter({ has: page.locator(`[data-icon-name="${name}"]`) })).toHaveCount(1);
    }
    await page.getByRole("button", { name: "Manage repository", exact: true }).click();
    const management = dialogHost(page, "Manage repository");
    await expect(management.getByRole("button", { name: "Refresh repository", exact: true })).toHaveCount(0);
    await management.getByRole("button", { name: "Close", exact: true }).click();
    await page.getByRole("button", { name: "Browse packages" }).click();
    const repositoryDialog = page.getByRole("dialog", { name: "Example packages", exact: true });
    const repositoryHost = dialogHost(page, "Example packages");
    await expect(repositoryDialog).toBeVisible();
    await expect(repositoryHost.getByRole("button", { name: "Refresh repository", exact: true })).toBeVisible();
    await expect(repositoryHost.getByRole("table", { name: "Repository packages" }).getByRole("columnheader")).toHaveText(["Enabled", "Package"]);
    for (const header of await repositoryHost.getByRole("columnheader").all()) {
        await expect(header).toHaveCSS("font-size", "14px");
        await expect(header).toHaveCSS("line-height", "20px");
        await expect(header).toHaveCSS("font-weight", "500");
        expect((await header.boundingBox())!.height).toBe(40);
    }
    const modalBounds = await repositoryDialog.boundingBox();
    const firstColumn = await repositoryHost.getByRole("columnheader", { name: "Package", exact: true }).boundingBox();
    const closeBounds = await repositoryHost.getByRole("button", { name: "Close", exact: true }).boundingBox();
    expect(modalBounds).not.toBeNull();
    expect(firstColumn).not.toBeNull();
    expect(closeBounds).not.toBeNull();
    expect(firstColumn!.x).toBeGreaterThanOrEqual(modalBounds!.x);
    expect(closeBounds!.x + closeBounds!.width).toBeLessThanOrEqual(modalBounds!.x + modalBounds!.width);
    expect(closeBounds!.y + closeBounds!.height).toBeLessThanOrEqual(modalBounds!.y + modalBounds!.height);
    await page.screenshot({ path: test.info().outputPath("repository-packages-dialog.png"), fullPage: false, animations: "disabled" });
    await repositoryHost.getByRole("button", { name: "Close", exact: true }).click();
    await expect(repositoryDialog).not.toBeVisible();
    await expectHeading(page, "Resources");
    await resources.getByRole("button", { name: "User Packages", exact: true }).click();
    await expectHeading(page, "Resources");
    await expect(resources.getByRole("button", { name: "User Packages", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByRole("button", { name: "Enroll folder" })).toBeVisible();
    await resources.getByRole("button", { name: "Templates", exact: true }).click();
    await expectHeading(page, "Resources");
    await expect(resources.getByRole("button", { name: "Templates", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByRole("table", { name: "Templates" }).getByRole("columnheader")).toHaveText(["Template name", "Template ID", "Template source", "Actions"]);
    await page.getByRole("row").filter({ has: page.getByRole("cell", { name: "com.vrclearn.alcomd.templates.vrchat.avatars.2022", exact: true }) })
        .getByRole("button", { name: "More actions for VRChat Avatars 2022", exact: true }).click();
    await page.getByRole("menuitem", { name: "View template", exact: true }).click();
    const templateDialog = page.getByRole("dialog", { name: "View template", exact: true });
    await expect(templateDialog).toBeVisible();
    await expect(dialogHost(page, "View template").getByLabel("Template ID", { exact: true })).toHaveValue("com.vrclearn.alcomd.templates.vrchat.avatars.2022");
    await expect(page.getByRole("button", { name: "Remove template", exact: true })).toHaveCount(0);
    await dialogHost(page, "View template").getByRole("button", { name: "Close", exact: true }).click();
    await expectHeading(page, "Resources");
    await resources.getByRole("button", { name: "Repositories", exact: true }).click();
    await expectHeading(page, "Resources");
});

test("Settings uses shared sections and Logs uses the Core operation log with Material filters", async ({ page }) => {
    await openHarness(page, "/projects");
    await navigationItem(page, "Settings").click();
    await expectHeading(page, "Settings");
    const sections = page.getByRole("navigation", { name: "Settings sections", exact: true });
    await expect(sections.getByRole("button")).toHaveText(["General", "Associations", "Appearance", "Clients"]);
    await expect(page.locator(".settings-section-heading h2:visible")).toHaveText(["Projects", "Backups", "Product updates", "Network", "Application maintenance"]);
    await expect(page.getByRole("region", { name: "Packages", exact: true, includeHidden: true })).toHaveCount(0);
    await expect(page.getByRole("region", { name: "System information", exact: true })).toHaveCount(0);
    await selectSettingsSection(page, "appearance");
    await expect(page.getByRole("form", { name: "Theme", exact: true })).toBeVisible();
    await selectSettingsSection(page, "associations");
    await expect(page.locator(".settings-section-heading h2:visible")).toHaveText(["Desktop associations", "Unity Hub Path", "Unity installations", "Default Unity launch arguments"]);
    const installations = page.getByRole("table", { name: "Unity installations", exact: true });
    await expect(installations.getByRole("columnheader")).toHaveText(["Version", "Path", "Source", "Actions"]);
    await expect(page.getByRole("button", { name: "Discover and refresh", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "Manually select", exact: true })).toBeVisible();
    const unityRow = installations.getByRole("row").filter({ hasText: "2022.3.22f1" });
    await unityRow.getByRole("button", { name: "Remove", exact: true }).click();
    const unityDialog = page.getByRole("dialog", { name: "Remove Unity installation", exact: true });
    await expect(unityDialog).toBeVisible();
    await expect(dialogHost(page, "Remove Unity installation")).toContainText("Only the ALCOMD registry entry is removed. The editor remains installed.");
    await dialogHost(page, "Remove Unity installation").getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(unityRow).toBeVisible();
    await navigationItem(page, "Logs").click();
    await expectHeading(page, "Logs");
    const logs = page.getByRole("table", { name: "Logs", exact: true });
    await expect(logs.getByRole("columnheader")).toHaveText(["Time", "Initiator", "Operation and step", "Target", "Result"]);
    await expect(logs).toHaveCSS("table-layout", "fixed");
    const filters = page.getByRole("group", { name: "Log filters", exact: true });
    for (const label of ["Initiator", "Status", "Operation type", "Record source", "Extension"]) {
        await expect(filters.getByRole("combobox", { name: label, exact: true })).toBeVisible();
    }
    await expect(page.getByRole("searchbox", { name: "Search logs", exact: true })).toBeVisible();
    await expect(page.getByText("No logs yet", { exact: true })).toBeVisible();
});

test("utility actions use modal dialogs and cancel clears drafts and returns focus", async ({ page }) => {
    const cases = [
        ["/resources/repositories", "Add repository", "Repository URL", "https://example.invalid/preserved.json"],
        ["/resources/templates", "Create template", "Template ID", "com.example.preserved"],
        ["/extensions", "Install extension", "Extension source URL", "https://example.invalid/preserved.json"]
    ] as const;
    for (const [route, title, field, value] of cases) {
        await openHarness(page, route);
        const control = page.getByLabel(field, { exact: true });
        await expect(control).toHaveCount(0);
        const trigger = page.getByRole("button", { name: title, exact: true });
        const openAction = async () => {
            await trigger.click();
        };
        await openAction();
        const dialog = page.getByRole("dialog", { name: title, exact: true });
        await expect(dialog).toBeVisible();
        await expect(dialogHost(page, title).getByLabel(field, { exact: true })).toBeVisible();
        await expect(dialog).toHaveCSS("border-radius", "28px");
        await control.fill(value);
        await page.screenshot({ path: test.info().outputPath(`${route.split("/").at(-1)}-action-dialog.png`), fullPage: false, animations: "disabled" });
        await dialogHost(page, title).getByRole("button", { name: "Cancel", exact: true }).click();
        await expect(dialog).not.toBeVisible();
        await expect(control).toHaveCount(0);
        await expect(trigger).toBeFocused();
        await openAction();
        await expect(control).toHaveValue("");
        await page.keyboard.press("Escape");
        await expect(dialog).not.toBeVisible();
        await expect(trigger).toBeFocused();
    }
});

test("desktop Settings uses labeled language and animation rows with inline Theme and no density mode", async ({ page }) => {
    await openHarness(page, "/settings");
    await selectSettingsSection(page, "appearance");
    await expectHeading(page, "Settings");
    const fields = page.locator(".settings-editor md-filled-select");
    await expect(fields).toHaveCount(4);
    await expect(page.getByRole("form", { name: "Theme", exact: true })).toBeVisible();
    await expect(page.getByRole("combobox", { name: "GUI animation", exact: true })).toBeVisible();
    await expect(page.getByRole("checkbox", { name: "Compact GUI", exact: true })).toHaveCount(0);
    await expect(page.locator("#settings-density")).toHaveCount(0);
    await expect(page.locator("html")).not.toHaveAttribute("data-density");
    const bounds = await fields.evaluateAll((elements) => elements.map((element) => {
        const rect = element.getBoundingClientRect();
        return { id: element.id, left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
    }));
    for (let index = 0; index < bounds.length; index++) {
        const current = bounds[index]!;
        expect(current.left, current.id).toBeGreaterThanOrEqual(260);
        expect(current.right, current.id).toBeLessThanOrEqual(1440);
        for (const other of bounds.slice(index + 1)) {
            const overlap = Math.min(current.right, other.right) > Math.max(current.left, other.left)
                && Math.min(current.bottom, other.bottom) > Math.max(current.top, other.top);
            expect(overlap, `${current.id} must not overlap ${other.id}`).toBe(false);
        }
    }
    const appearanceRows = page.getByRole("region", { name: "Appearance", exact: true }).locator(".settings-section-content > div");
    await expect(appearanceRows).toHaveCount(2);
    const rows = await appearanceRows.evaluateAll((elements) => elements.map((element) => {
        const rect = element.getBoundingClientRect();
        return { top: rect.top, bottom: rect.bottom };
    }));
    expect(rows[0]!.bottom).toBeLessThanOrEqual(rows[1]!.top);
});

test("ordinary Settings save without page refresh and remain accepted across navigation", async ({ page }) => {
    await openHarness(page, "/settings");
    await selectSettingsSection(page, "appearance");
    const rememberWindow = page.getByRole("checkbox", { name: "Remember window size and maximized state", exact: true });
    await expect(rememberWindow).not.toBeChecked();
    await rememberWindow.check();
    await expect.poll(() => page.evaluate(() => window.settingsWrites.length)).toBe(1);
    await expect(page.locator("html")).not.toHaveAttribute("data-density");
    await expect(page.locator('.utility-workspace-toolbar [data-icon-name="refresh"]')).toHaveCount(0);
    await expect(rememberWindow).toBeChecked();
    await navigationItem(page, "Projects").click();
    await expectHeading(page, "Projects");
    await expect(page.getByRole("dialog", { name: "Discard unsaved changes?", exact: true })).toHaveCount(0);
    await navigationItem(page, "Settings").click();
    await selectSettingsSection(page, "appearance");
    await expect(rememberWindow).toBeChecked();
    expect(await page.evaluate(() => window.settingsWrites)).toEqual([{ expectedRevision: 7, revision: 8 }]);
    expect(await page.evaluate(() => window.settingsRequests)).toEqual([{ expectedRevision: 7, update: { window: { rememberState: true } } }]);
});

test("utility desktop evidence includes the full application window", async ({ page }) => {
    const directory = "../../target/m7-v3-recheck-20260919/browser";
    const routes = [
        ["project-packages", "/projects/00000000-0000-4000-8000-000000000101/packages", "<private-project>"],
        ["project-unity", "/projects/00000000-0000-4000-8000-000000000101/unity", "Project Unity"],
        ["repositories", "/resources/repositories", "Resources"],
        ["repository", "/resources/repositories/00000000-0000-4000-8000-000000000102", "Repository"],
        ["user-packages", "/resources/user-packages", "Resources"],
        ["templates", "/resources/templates", "Resources"],
        ["settings", "/settings", "Settings"],
        ["tasks", "/operations", "Tasks"],
        ["task", "/operations/00000000-0000-4000-8000-000000000105", "Operation detail"],
        ["extensions", "/extensions", "Extensions"],
        ["extension", "/extensions/com.vrclearn.discord", "Extension detail"],
        ["extension-ui", "/extensions/com.vrclearn.discord/ui/main", "Workspace"],
        ["logs", "/logs", "Logs"],
        ["about", "/about", "About"]
    ] as const;
    for (const [name, route, heading] of routes) {
        await openHarness(page, route);
        await expectHeading(page, heading);
        await expect(page.getByRole("main").locator(".loading-state")).toHaveCount(0);
        await expect(page.getByRole("main").locator(".route-state--error")).toHaveCount(0);
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({ path: `${directory}/${name}.png`, fullPage: false, animations: "disabled" });
    }
    await openHarness(page, "/projects");
    await page.getByRole("button", { name: "Backups", exact: true }).first().click();
    const backupDialog = page.locator("md-dialog[open]");
    await expect(backupDialog.getByRole("textbox", { name: "Save location", exact: true })).toHaveValue("C:\\Fixture\\Backups");
    await expect(backupDialog.getByRole("textbox", { name: "File name", exact: true })).toHaveValue(/\.zip$/);
    await expect(backupDialog.locator('[slot="actions"]')).toHaveCount(0);
    await expect(backupDialog.locator(".dialog-actions").getByRole("button", { name: "Create backup", exact: true })).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: `${directory}/backups.png`, fullPage: false, animations: "disabled" });
    await page.goto("/browser-harness.html?route=%2Fresources%2Fuser-packages&state=package-user-source");
    await expectHeading(page, "Resources");
    const userPackages = page.getByRole("table", { name: "User Packages", exact: true });
    await expect(userPackages.getByRole("row").filter({ hasText: "Local avatar tools" })).toBeVisible();
    await expect(userPackages).toHaveAttribute("data-sizing", "content");
    await expect(userPackages).toHaveCSS("table-layout", "auto");
    const removeEnrollment = page.getByRole("button", { name: "Remove enrollment", exact: true });
    await expect(removeEnrollment).toBeVisible();
    await expect(userPackages.locator('md-icon-button').filter({ has: page.locator('[data-icon-name="close"]') })).toHaveCount(1);
    await expect(userPackages.locator('md-icon-button').filter({ has: page.locator('[data-icon-name="refresh"]') })).toHaveCount(1);
    const [tableBox, removeBox] = await Promise.all([userPackages.boundingBox(), removeEnrollment.boundingBox()]);
    expect(tableBox).not.toBeNull();
    expect(removeBox).not.toBeNull();
    expect((removeBox?.x ?? 0) + (removeBox?.width ?? 0)).toBeLessThanOrEqual((tableBox?.x ?? 0) + (tableBox?.width ?? 0));
    await page.screenshot({ path: `${directory}/user-packages-populated.png`, fullPage: false, animations: "disabled" });
});

async function openHarness(page: Page, route: string) {
    await page.goto(`/browser-harness.html?route=${encodeURIComponent(route)}&state=ready`);
}

function dialogHost(page: Page, title: string) {
    // The accessible native dialog lives inside the Material host's shadow root;
    // form controls are slotted light DOM and must be located from that host.
    return page.locator("md-dialog").filter({ has: page.getByRole("heading", { name: title, exact: true }) });
}

async function expectHeading(page: Page, name: string) {
    await expect(page.getByRole("heading", { level: 1, name, exact: true })).toBeVisible();
}

function navigationItem(page: Page, name: string) {
    return page.locator("#primary-navigation md-list-item").filter({
        has: page.locator(".navigation-item-label", { hasText: new RegExp(`^${name}$`) })
    });
}
