import { selectSettingsSection } from "./settings-sections";
import { selectRestoreBackup } from "./restore-project-actions";
import { selectActionMenuItem } from "./material-menu-actions";
import { expect, test, type Page } from "@playwright/test";
import { expectRequestError } from "./request-error-assertions";
import { openLocalExtensionInstall } from "./extension-install-entry";

test("keyboard navigation moves routes and focuses the destination heading", async ({ page }) => {
    await openHarness(page, "/");
    await expect(page.getByRole("heading", { level: 1, name: "Projects", exact: true })).toBeFocused();
    const projects = navigationItem(page, "Projects");
    await projects.focus();
    await expect(projects).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading", { level: 1, name: "Projects" })).toBeFocused();
    expect(await navigationItem(page, "Projects").evaluate((element) => element.getAttribute("aria-current"))).toBe("page");

    const settings = navigationItem(page, "Settings");
    await settings.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeFocused();
    await selectSettingsSection(page, "appearance");
    await expect(page.getByRole("form", { name: "Theme", exact: true })).toBeVisible();
    const mode = page.getByRole("combobox", { name: "Color mode", exact: true });
    await mode.focus();
    await expect(mode).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(page.getByRole("option", { name: "System", exact: true })).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(page.getByRole("option", { name: "Light", exact: true })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator("#theme-mode")).toHaveJSProperty("value", "light");
    await expect(page.locator("#theme-mode")).toHaveJSProperty("open", false);
    await expect(mode).toBeFocused();
    await expect.poll(() => page.evaluate(() => window.settingsRequests)).toEqual([{ expectedRevision: 7, update: { appearance: { mode: "light" } } }]);
});

test("H1 shell exposes the approved user areas without promoting internal routes", async ({ page }) => {
    await openHarness(page, "/projects");
    for (const name of ["Projects", "Resources", "Settings"]) {
        await expect(navigationItem(page, name)).toBeVisible();
    }
    await expect(navigationItem(page, "Extensions")).toBeVisible();
    for (const hiddenRoute of ["Home", "Repositories", "Templates", "Unity", "Operations", "Activity", "Technical Logs"]) {
        await expect(navigationItem(page, hiddenRoute)).toHaveCount(0);
    }
    await expect(navigationItem(page, "Tasks")).toBeVisible();
    await expect(navigationItem(page, "About")).toBeVisible();

    await navigationItem(page, "Resources").click();
    await expect(page.getByRole("heading", { level: 1, name: "Resources" })).toBeFocused();
    expect(await navigationItem(page, "Resources").evaluate((element) => element.getAttribute("aria-current"))).toBe("page");
});

test("modal traps focus, closes on Escape, and restores the invoking control", async ({ page }) => {
    await openHarness(page, "/projects");
    const invoke = page.getByRole("button", { name: "More project creation options" });
    await selectActionMenuItem(invoke, page.getByRole("menuitem", { name: "Add existing project", exact: true }));
    const dialog = page.getByRole("dialog", { name: "Register this project?" });
    await expect(dialog).toBeVisible();
    const drop = page.getByRole("button", { name: "Drop a folder here or click to select", exact: true });
    await expect(drop).toBeFocused();
    await expect(page.getByRole("button", { name: "Confirm" })).toBeDisabled();
    await page.getByRole("textbox", { name: "Project location", exact: true }).fill("C:\\Fixture\\Avatar");
    await page.getByRole("button", { name: "Confirm" }).focus();
    await page.keyboard.press("Shift+Tab");
    await expect(page.getByRole("button", { name: "Cancel" })).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(page.getByRole("button", { name: "Select", exact: true })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(invoke).toBeFocused();
});

test("ordinary route changes never replace content with capability negotiation", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fprojects&state=ready&slowStatus=1");
    await expect(page.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
    await page.evaluate(() => {
        window.capabilityLoadingScreens = [];
        // Record transient mounts as well as stable states; retrying assertions can miss a single frame.
        const observer = new MutationObserver((records) => {
            for (const record of records) for (const node of record.addedNodes) {
                if (!(node instanceof Element)) continue;
                const loading = node.matches(".loading-state, .page-loading-state") ? [node] : node.querySelectorAll(".loading-state, .page-loading-state");
                for (const state of loading) {
                    if (state.textContent?.includes("Checking daemon capabilities.")) window.capabilityLoadingScreens.push(state.textContent);
                }
            }
        });
        observer.observe(document.getElementById("main-content")!, { childList: true, subtree: true });
    });
    for (const [item, heading] of [["Resources", "Resources"], ["Settings", "Settings"], ["Projects", "Projects"]] as const) {
        await navigationItem(page, item).click();
        await expect(page.getByRole("heading", { level: 1, name: heading, exact: true })).toBeVisible();
    }
    await navigationItem(page, "Resources").focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("table", { name: "Repositories", exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.capabilityLoadingScreens)).toEqual([]);
    await expect(page.getByRole("heading", { level: 1, name: "Resources", exact: true })).toBeFocused();
});

test("loading, empty, error, and disconnected states have stable live semantics", async ({ page }) => {
    await openHarness(page, "/projects", "loading");
    await expect(page.getByRole("status").filter({ hasText: "Loading" })).toBeVisible();

    await openHarness(page, "/projects", "empty");
    await expect(page.getByRole("status").filter({ hasText: "No registered projects" })).toBeVisible();

    await openHarness(page, "/projects", "error");
    await expect(page.getByRole("heading", { level: 2, name: "Request failed", exact: true })).toBeVisible();
    await expectRequestError(page.getByRole("alert"), "internal_error");

    await openHarness(page, "/projects", "disconnected");
    await expect(page.getByRole("heading", { level: 2, name: "Not connected to Core", exact: true })).toBeVisible();
    await expectRequestError(page.getByRole("alert"), "daemon_unavailable");
    await expect(page.getByRole("button", { name: "Reconnect and retry" })).toBeVisible();
});

test("same-route reconnect refreshes negotiated capabilities before restoring actions", async ({ page }) => {
    await openHarness(page, "/projects", "disconnected");
    await expect(page.getByRole("heading", { level: 2, name: "Not connected to Core", exact: true })).toBeVisible();
    await expectRequestError(page.getByRole("alert"), "daemon_unavailable");
    await expect(page.getByRole("button", { name: "Create project", exact: true })).toBeDisabled();
    await page.getByRole("button", { name: "Reconnect and retry" }).click();
    await expect(page.getByRole("heading", { level: 2, name: "Not connected to Core", exact: true })).toBeVisible();
    await expectRequestError(page.getByRole("alert"), "daemon_unavailable");
    await expect(page.getByRole("button", { name: "Create project", exact: true })).toBeDisabled();
    await page.evaluate(() => window.dispatchEvent(new Event("test-daemon-online")));
    await page.getByRole("button", { name: "Reconnect and retry" }).click();
    await expect(page.getByRole("button", { name: "Create project", exact: true })).toBeEnabled();
    await expect(page.getByRole("button", { name: "Manage", exact: true })).toBeEnabled();
    await expect(page.getByRole("alert")).toHaveCount(0);
    expect(new URL(page.url()).pathname).toBe("/projects");
});

test("startup failures identify the failed stage and keep private diagnostics out of the UI", async ({ page }) => {
    for (const code of ["store_unavailable", "data_layout_invalid", "core_settings_invalid", "core_extensions_failed", "core_launch_failed", "core_exited"]) {
        await page.goto("/browser-harness.html?route=%2Fprojects&startupFailure=" + code);
        const alert = page.getByRole("alert");
        await expectRequestError(alert, code);
        await expect(alert).not.toContainText("private startup diagnostic fixture");
        await expect(alert).not.toContainText("unrecognized reason");
        await expect(page.getByRole("button", { name: "Reconnect and retry" })).toBeVisible();
    }
});

for (const [locale, heading, detail, action] of [
    ["zh-CN", "本地数据库结构不兼容", "原有数据未修改", "重新检查"],
    ["ja-JP", "ローカルデータベースの構造に互換性がありません", "既存のデータは変更されていません", "再確認"],
] as const) {
    test.describe(locale, () => {
        test.use({ locale });
        test("schema failures use the browser language before settings load", async ({ page }) => {
            await page.goto("/browser-harness.html?route=%2Fprojects&startupSchemaError=1&settings-read-error=1");
            await expect(page.getByRole("heading", { name: heading, exact: true })).toBeVisible();
            await expect(page.getByRole("alert")).toContainText(detail);
            await expect(page.getByRole("alert")).toContainText("data_schema_unsupported");
            await expect(page.getByRole("button", { name: action, exact: true })).toBeVisible();
        });
    });
}

test("a local state schema startup rejection survives through the first project read and offers a reconnect", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fprojects&startupSchemaError=1");
    const alert = page.getByRole("alert");
    await expectRequestError(alert, "data_schema_unsupported");
    await expect(page.getByRole("heading", { level: 2, name: "Incompatible local database structure", exact: true })).toBeVisible();
    await expect(alert).toContainText("Core cannot start with this database structure. Your data has not been changed. Use a compatible version of ALCOMD, then check again.");
    await expect(alert).not.toContainText("private startup diagnostic fixture");
    await expect(page.getByRole("button", { name: "Create project", exact: true })).toBeDisabled();

    await page.getByRole("button", { name: "Check again", exact: true }).click();
    await expectRequestError(alert, "data_schema_unsupported");

    await page.evaluate(() => window.dispatchEvent(new Event("test-daemon-online")));
    await page.getByRole("button", { name: "Check again", exact: true }).click();
    await expect(page.getByRole("table", { name: "Projects", exact: true })).toBeVisible();
    await expect(alert).toHaveCount(0);
});

test("Settings retry reconnects shared capabilities before restoring utility and project actions", async ({ page }) => {
    await openHarness(page, "/settings", "disconnected");
    await expectRequestError(page.getByRole("alert"), "daemon_unavailable");
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    await expectRequestError(page.getByRole("alert"), "daemon_unavailable");

    await page.evaluate(() => window.dispatchEvent(new Event("test-daemon-online")));
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    await selectSettingsSection(page, "associations");
    await expect(page.getByRole("button", { name: "Discover and refresh", exact: true })).toBeEnabled();
    await expect(page.getByRole("button", { name: "Manually select", exact: true })).toBeEnabled();
    await expect(page.getByRole("button", { name: "Download Unity Hub", exact: true })).toBeEnabled();
    await expect(page.getByText("Unity installations are unavailable on this connection.", { exact: true })).toHaveCount(0);
    await expect(page.getByRole("table", { name: "Unity installations", exact: true }).locator("tbody tr")).toHaveCount(1);
    await expect(page.getByRole("alert")).toHaveCount(0);

    await navigationItem(page, "Projects").click();
    await expect(page.getByRole("button", { name: "Create project", exact: true })).toBeEnabled();
    await expect(page.getByRole("button", { name: "Manage", exact: true })).toBeEnabled();
});

test("every M1-M7 official GUI route resolves through the typed client", async ({ page }) => {
    await openHarness(page, "/projects");
    const titleStyle = (element: Element) => {
        const style = getComputedStyle(element);
        return {
            fontSize: style.fontSize, fontWeight: style.fontWeight, lineHeight: style.lineHeight, color: style.color,
            margin: style.margin, flex: style.flex, whiteSpace: style.whiteSpace
        };
    };
    const headerGeometry = (element: Element) => {
        const header = element.closest("header")!;
        const style = getComputedStyle(header);
        const bounds = header.getBoundingClientRect();
        const canvas = document.getElementById("main-content")!.getBoundingClientRect();
        return {
            shared: header.classList.contains("page-header"),
            left: bounds.left - canvas.left, top: bounds.top - canvas.top,
            width: bounds.width, height: bounds.height,
            padding: style.padding, gap: style.gap, alignItems: style.alignItems, flexWrap: style.flexWrap
        };
    };
    const projectsTitleStyle = await page.getByRole("heading", { level: 1, name: "Projects", exact: true }).evaluate(titleStyle);
    const projectsHeaderGeometry = await page.getByRole("heading", { level: 1, name: "Projects", exact: true }).evaluate(headerGeometry);
    const projectsTitlePosition = await page.getByRole("heading", { level: 1, name: "Projects", exact: true }).evaluate((element) => {
        const bounds = element.getBoundingClientRect();
        const canvas = document.getElementById("main-content")!.getBoundingClientRect();
        return { left: bounds.left - canvas.left, top: bounds.top - canvas.top };
    });
    await logHeaderGeometryDiagnostics(page, "projects-baseline", projectsHeaderGeometry);
    const sidebarRoutes = new Set(["/", "/projects", "/resources/repositories", "/resources/user-packages", "/resources/templates", "/operations", "/extensions", "/settings", "/about"]);
    const routes = [
        ["/", "Projects"],
        ["/projects", "Projects"],
        ["/projects/00000000-0000-4000-8000-000000000101", "<private-project>"],
        ["/projects/00000000-0000-4000-8000-000000000101/packages", "<private-project>"],
        ["/projects/00000000-0000-4000-8000-000000000101/unity", "Project Unity"],
        ["/resources/repositories", "Resources"],
        ["/resources/user-packages", "Resources"],
        ["/resources/repositories/00000000-0000-4000-8000-000000000102", "Repository"],
        ["/resources/templates", "Resources"],
        ["/operations", "Tasks"],
        ["/operations/00000000-0000-4000-8000-000000000105", "Operation detail"],
        ["/extensions", "Extensions"],
        ["/extensions/com.vrclearn.discord", "Extension detail"],
        ["/extensions/com.vrclearn.discord/ui/main", "Workspace"],
        ["/settings", "Settings"],
        ["/about", "About"]
    ] as const;
    for (const [route, title] of routes) {
        await openHarness(page, route);
        const main = page.getByRole("main");
        const heading = main.getByRole("heading", { level: 1, name: title, exact: true });
        await expect(heading).toBeVisible();
        if (route === "/settings") await expect(page).toHaveURL((url) => url.pathname === "/settings/general");
        const pageHeader = main.locator(".page-header");
        const isProjectsList = route === "/" || route === "/projects";
        await expect(pageHeader.locator('[data-icon-name="refresh"]')).toHaveCount(isProjectsList ? 1 : 0);
        if (isProjectsList) {
            await expect(pageHeader.getByRole("button", { name: "Refresh all projects", exact: true })).toBeVisible();
        }
        const refresh = main.locator(".package-workspace-toolbar .package-refresh-action")
            .filter({ has: page.locator('[data-icon-name="refresh"]') });
        const hasRefresh = route === "/projects/00000000-0000-4000-8000-000000000101" || route === "/projects/00000000-0000-4000-8000-000000000101/packages";
        await expect(refresh).toHaveCount(hasRefresh ? 1 : 0);
        if (hasRefresh) {
            await expect(refresh.getByRole("button")).toHaveAccessibleName(/^(Refresh|Working)/);
            await expect(refresh).toHaveText("");
            const position = await refresh.evaluate((element) => {
                const title = element.closest("header")!.querySelector(".page-title, h2")!.getBoundingClientRect();
                const button = element.getBoundingClientRect();
                return { gap: button.left - title.right, center: Math.abs(button.top + button.height / 2 - title.top - title.height / 2) };
            });
            expect(position.gap, route).toBeGreaterThanOrEqual(0);
            expect(position.gap, route).toBeLessThanOrEqual(20);
            expect(position.center, route).toBeLessThanOrEqual(1);
        }
        if (sidebarRoutes.has(route)) {
            const sidebarLabel = page.locator('#primary-navigation .navigation-item[selected] .navigation-item-label');
            await expect(sidebarLabel).toHaveCount(1);
            await expect(heading).toHaveText(await sidebarLabel.innerText());
        }
        expect(await heading.evaluate(titleStyle)).toEqual(projectsTitleStyle);
        const observedHeaderGeometry = await heading.evaluate(headerGeometry);
        try {
            expect(observedHeaderGeometry, route).toEqual(projectsHeaderGeometry);
        } finally {
            if (route === "/projects/00000000-0000-4000-8000-000000000101") {
                await logHeaderGeometryDiagnostics(page, "project-detail", observedHeaderGeometry);
            }
        }
        // Contextual detail headers may lead with Back or carry a project path.
        // Sidebar destinations must place the heading at exactly the Projects position.
        if (sidebarRoutes.has(route)) {
            expect(await heading.evaluate((element) => {
                const bounds = element.getBoundingClientRect();
                const canvas = document.getElementById("main-content")!.getBoundingClientRect();
                return { left: bounds.left - canvas.left, top: bounds.top - canvas.top };
            }), route).toEqual(projectsTitlePosition);
        }
        // A clipped 1px heading is technically visible to Playwright, but not to the owner.
        expect(await heading.evaluate((element) => {
            const bounds = element.getBoundingClientRect();
            const atCenter = document.elementFromPoint(bounds.left + bounds.width / 2, bounds.top + bounds.height / 2);
            return bounds.width > 20 && bounds.height > 20 && atCenter !== null && element.contains(atCenter);
        })).toBe(true);
        if (["/projects", "/resources/repositories", "/settings"].includes(route)) {
            await main.locator(".page-header").screenshot({ path: test.info().outputPath(`header-${route.split("/").at(-1)}.png`) });
        }
        await expect(main.locator('.route-state[role="alert"]')).toHaveCount(0);
    }
});

async function logHeaderGeometryDiagnostics(page: Page, phase: string, original: unknown) {
    try {
        const samples = await page.evaluate(async () => {
            const header = document.getElementById("route-title")?.closest("header");
            if (header === null || header === undefined) return { missingHeader: true };
            const inspect = (element: Element) => {
                const bounds = element.getBoundingClientRect();
                const style = getComputedStyle(element);
                return {
                    tag: element.tagName, class: element.className.slice(0, 120), text: element.textContent?.trim().slice(0, 64),
                    x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height,
                    clientWidth: element.clientWidth, scrollWidth: element.scrollWidth,
                    fontFamily: style.fontFamily.slice(0, 160), fontSize: style.fontSize, lineHeight: style.lineHeight,
                    display: style.display, minHeight: style.minHeight, padding: style.padding, flex: style.flex
                };
            };
            const controls = Array.from(header.querySelectorAll<HTMLElement & { updateComplete?: Promise<unknown> }>("md-filled-select, md-filled-button, md-filled-tonal-button, md-text-button, md-icon-button")).slice(0, 8);
            const snapshot = () => ({
                atMs: performance.now(), viewport: { width: innerWidth, height: innerHeight, scale: devicePixelRatio },
                fonts: { status: document.fonts.status, faces: Array.from(document.fonts).slice(0, 6).map((font) => ({ family: font.family.slice(0, 80), status: font.status })) },
                header: inspect(header), children: Array.from(header.children).slice(0, 6).map(inspect), controls: controls.map(inspect)
            });
            const before = snapshot();
            let timer = 0;
            const completion = Promise.all([document.fonts.ready, ...controls.map((element) => element.updateComplete)]).then(async () => {
                await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
                await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
                return "complete";
            });
            const wait = await Promise.race([completion, new Promise<string>((resolve) => { timer = window.setTimeout(() => resolve("diagnostic_budget_exhausted"), 300); })]);
            clearTimeout(timer);
            return { before, wait, after: snapshot() };
        });
        const session = await page.context().newCDPSession(page);
        const platformFonts = [];
        try {
            await session.send("DOM.enable");
            await session.send("CSS.enable");
            const { root } = await session.send("DOM.getDocument");
            for (const selector of ["#route-title", ".page-header-subtitle span"]) {
                const { nodeId } = await session.send("DOM.querySelector", { nodeId: root.nodeId, selector });
                if (nodeId !== 0) {
                    const { fonts } = await session.send("CSS.getPlatformFontsForNode", { nodeId });
                    platformFonts.push({ selector, fonts: fonts.slice(0, 6).map((font) => ({ familyName: font.familyName.slice(0, 120), postScriptName: font.postScriptName.slice(0, 120), isCustomFont: font.isCustomFont, glyphCount: font.glyphCount })) });
                }
            }
        } finally {
            await session.detach();
        }
        console.log("M7_HEADER_GEOMETRY " + JSON.stringify({ phase, original, samples, platformFonts }));
    } catch (error) {
        console.log("M7_HEADER_GEOMETRY " + JSON.stringify({ phase, original, diagnosticError: String(error).slice(0, 240) }));
    }
}

test("project workspace keeps package discovery and user actions in project context", async ({ page }) => {
    await openHarness(page, "/projects/00000000-0000-4000-8000-000000000101");
    await expect(page.getByRole("heading", { level: 1, name: "<private-project>" })).toBeVisible();
    await expect(page.getByRole("heading", { level: 2, name: "Packages" })).toBeVisible();
    await expect(page.getByRole("navigation", { name: "Project actions" }).getByRole("button", { name: "Open Unity" })).toBeVisible();
    const menu = page.locator(".project-workspace-header .alcomd-split-button-options");
    const lifecycle = await menu.evaluateHandle((element) => ({
        opened: new Promise<void>((resolve) => element.addEventListener("opened", () => resolve(), { once: true })),
        closed: new Promise<void>((resolve) => element.addEventListener("closed", () => resolve(), { once: true }))
    }));
    try {
        await page.getByRole("button", { name: "More actions for <private-project>", exact: true }).click();
        await lifecycle.evaluate((events) => events.opened);
        await expect(page.getByRole("menuitem", { name: "Backups", exact: true })).toBeVisible();
        await page.keyboard.press("Escape");
        await lifecycle.evaluate((events) => events.closed);
    } finally {
        await lifecycle.dispose();
    }
    await expect(page.getByRole("button", { name: "More actions for <private-project>", exact: true })).toBeFocused();
    const row = page.getByRole("row").filter({ hasText: "Avatar tools" });
    await expect(row).toContainText("com.example.avatar");
    await expect(row).toContainText("1.2.3");
    await expect(row).toContainText("Example packages");
    const search = page.getByRole("searchbox", { name: "Search packages", exact: true });
    await search.fill("not present");
    await expect(search).toHaveValue("not present");
    await expect(page.getByRole("status").filter({ hasText: "No matching packages" })).toBeVisible();
    await search.fill("");
    await row.getByRole("button", { name: "Update" }).click();
    const dialog = page.locator("md-dialog").filter({ hasText: "Apply package changes?" });
    await expect(dialog).toContainText("Avatar tools");
    await expect(dialog.locator('strong[title="com.example.avatar"]')).toBeVisible();
    await expect(dialog).not.toContainText(/plan|revision|fingerprint/i);
});

test("settings are labeled, revisioned, and ordinary preferences save through the typed client", async ({ page }) => {
    await openHarness(page, "/settings");
    await selectSettingsSection(page, "appearance");
    const theme = page.getByRole("form", { name: "Theme", exact: true });
    await expect(theme).toBeVisible();
    const color = page.locator("#theme-source").getByRole("textbox");
    await expect(color).toHaveAccessibleName("Source color");
    await expect(color).toHaveAccessibleDescription("");
    await color.fill("#315DA8");
    await expect(page.locator("html")).toHaveAttribute("data-source-color", "#315DA8");
    await expect(theme.getByRole("button", { name: /^(Save|Cancel)$/ })).toHaveCount(0);
    await expect.poll(() => page.evaluate(() => window.settingsWrites.length)).toBe(1);
    await page.getByRole("checkbox", { name: "Remember window size and maximized state", exact: true }).check();
    await expect.poll(() => page.evaluate(() => window.settingsWrites.length)).toBe(2);
    await selectMaterialOption(page.locator("md-filled-select#settings-motion"), "full");
    await expect.poll(() => page.evaluate(() => window.settingsWrites.length)).toBe(3);
    await selectMaterialOption(page.locator("md-filled-select#settings-motion"), "reduced");
    await expect.poll(() => page.evaluate(() => window.settingsWrites.length)).toBe(4);
    await selectSettingsSection(page, "appearance");
    await selectMaterialOption(page.locator("md-filled-select#settings-locale"), "zh-CN");
    await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
    await navigationItem(page, "项目").click();
    await expect(page.getByRole("heading", { level: 1, name: "项目" })).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await navigationItem(page, "设置").click();
    await selectSettingsSection(page, "appearance");
    await expect(page.getByRole("checkbox", { name: "记住窗口大小和最大化状态", exact: true })).toBeChecked();
    await expect(page.locator("#settings-motion")).toHaveJSProperty("value", "reduced");
    expect(await page.evaluate(() => window.settingsWrites)).toEqual([
        { expectedRevision: 7, revision: 8 }, { expectedRevision: 8, revision: 9 },
        { expectedRevision: 9, revision: 10 }, { expectedRevision: 10, revision: 11 }, { expectedRevision: 11, revision: 12 }
    ]);
    await expect(page.locator("html")).toHaveAttribute("data-source-color", "#315DA8");
});

test("package changes use a v3-style confirmation while the durable Plan stays internal", async ({ page }) => {
    await openHarness(page, `/projects/00000000-0000-4000-8000-000000000101/packages`);
    await page.getByRole("row").filter({ hasText: "Avatar tools" }).getByRole("button", { name: "Update" }).click();
    const dialog = page.locator("md-dialog").filter({ hasText: "Apply package changes?" });
    await expect(dialog).toContainText("Review the changes ALCOMD will make");
    await expect(dialog).toContainText("Avatar tools");
    await expect(dialog.locator('strong[title="com.example.avatar"]')).toBeVisible();
    await expect(dialog).not.toContainText(/plan|revision|fingerprint/i);
    await page.getByRole("button", { name: "Apply changes" }).click();
    const follow = page.getByRole("status").filter({ hasText: "Package changes" });
    await expect(follow).toContainText(/running|succeeded/);
    await expect(follow).toContainText("succeeded", { timeout: 3_000 });
    await expect(follow.getByRole("progressbar", { name: "Package changes progress" })).toHaveAttribute("aria-valuenow", "100");
});

test("a changed project is explained without exposing stale Plan internals", async ({ page }) => {
    await openHarness(page, "/projects/00000000-0000-4000-8000-000000000101/packages", "stale");
    await page.getByRole("row").filter({ hasText: "Avatar tools" }).getByRole("button", { name: "Update" }).click();
    await page.getByRole("button", { name: "Apply changes" }).click();
    await expect(page.getByRole("alert")).toContainText("This project changed");
    await expect(page.getByRole("alert")).toContainText("plan_stale");
    await expect(page.getByRole("status").filter({ hasText: "Package changes" })).toHaveCount(0);
});

test("direct writes and the remaining high-impact workflows retain confirmation and Operation boundaries", async ({ page }) => {
    await openHarness(page, "/projects");
    await selectActionMenuItem(page.getByRole("button", { name: "More project creation options" }), page.getByRole("menuitem", { name: "Add existing project", exact: true }));
    await page.getByRole("button", { name: "Select", exact: true }).click();
    await expect(page.getByRole("textbox", { name: "Project location", exact: true })).toHaveValue("C:\\Fixture\\Avatar");
    await page.getByRole("button", { name: "Confirm" }).click();
    await expect(page.getByRole("dialog", { name: "Register this project?", exact: true })).toHaveCount(0);
    expect(await page.evaluate(() => window.coreEvents.rpcRequests.filter(request => request.method === "projectRegister").length)).toBe(1);

    await openHarness(page, "/resources/repositories");
    await page.getByRole("button", { name: "Add repository", exact: true }).click();
    await page.getByLabel("Repository URL").fill("https://packages.example.invalid/index.json");
    await page.getByRole("button", { name: "Review repository" }).click();
    await expect(page.getByRole("dialog", { name: "Add repository", exact: true })).toBeVisible();
    await page.locator("md-dialog[open]").getByRole("button", { name: "Add repository", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "Add repository", exact: true })).toHaveCount(0);
    expect(await page.evaluate(() => window.coreEvents.rpcRequests.filter(request => request.method === "repositoryRegister").length)).toBe(1);

    await openHarness(page, "/resources/templates");
    await page.getByRole("button", { name: "Create template", exact: true }).click();
    await page.getByLabel("Template ID", { exact: true }).fill("com.example.accessibility");
    await page.getByLabel("Display name", { exact: true }).fill("Accessibility fixture");
    await clickDialogAction(page, "Create template", "Save template");
    await expect(page.getByRole("row").filter({ hasText: "com.example.accessibility" })).toBeVisible();

    await openHarness(page, "/projects");
    await page.getByRole("button", { name: "Backups", exact: true }).first().click();
    await clickDialogAction(page, "Create backup", "Create backup");
    const backupDialog = page.locator("md-dialog[open]").filter({ has: page.getByRole("heading", { name: "Create backup", exact: true }) });
    await expect(backupDialog.locator(".operation-follow")).toContainText("Create backup");
    await expect(backupDialog.getByRole("status")).toContainText("succeeded");
    await backupDialog.getByRole("button", { name: "Close", exact: true }).click();
    await expect(backupDialog).toHaveCount(0);

    await openHarness(page, "/projects");
    await selectRestoreBackup(page);
    await page.getByLabel("Project name", { exact: true }).fill("Restored");
    await clickDialogAction(page, "Restore project", "Restore project");
    await expect(page.locator(".operation-follow")).toContainText("Restore project");

    await openHarness(page, "/extensions");
    await openLocalExtensionInstall(page);
    const installDialog = page.locator("md-dialog[open]");
    const packagePath = "C:\\Fixture\\extension.alcomdextension";
    await installDialog.getByLabel("Extension package", { exact: true }).fill(packagePath);
    await expect(installDialog.getByLabel("Expected registry revision", { exact: true })).toHaveCount(0);
    await installDialog.getByRole("button", { name: "Preview extension", exact: true }).click();
    await expect(installDialog.getByText("Archive SHA-256", { exact: true })).toBeVisible();
    const installRequests = () => page.evaluate(() => window.coreEvents.rpcRequests.filter(({ method }) => method === "extensionPlanInstall" || method === "extensionApplyInstall"));
    expect(await installRequests()).toEqual([{ method: "extensionPlanInstall", args: [packagePath, 0, { enable: false }] }]);
    await clickDialogAction(page, "Install extension", "Install extension");
    await expect(page.getByRole("status").filter({ hasText: "Install extension" })).toBeVisible();
    expect((await installRequests()).map(({ method }) => method)).toEqual(["extensionPlanInstall", "extensionApplyInstall"]);

    await page.goto("/browser-harness.html?route=/operations/00000000-0000-4000-8000-000000000105&state=ready&hold-core-operation=1");
    await page.getByRole("button", { name: "Cancel operation" }).click();
    await clickDialogAction(page, "Request cancellation?", "Confirm");
    await expect(page.locator(".operation-follow")).toContainText("cancelling");
    await expect(page.getByRole("dialog", { name: "Request cancellation?", exact: true })).toHaveCount(0);
    expect(await page.evaluate(() => window.coreEvents.rpcRequests.filter(request => request.method === "operationCancel").length)).toBe(1);


});

test("failed and cancelled Operations expose stable terminal states", async ({ page }) => {
    for (const state of ["failed", "cancelled"] as const) {
        await page.goto("/browser-harness.html?route=/operations&hold-core-operation=1");
        const id = await page.evaluate(async () => (await window.fixtureCore.stateCheck(crypto.randomUUID())).operationId);
        await page.evaluate(({ id, state }) => window.completeGuiTask(id, state), { id, state });
        await page.getByRole("row").filter({ hasText: "Check state" }).getByRole("button", { name: "View operation", exact: true }).click();
        const main = page.getByRole("main");
        await expect(main.getByRole("status")).toContainText(state);
        await expect(main.getByRole("button", { name: "Cancel operation" })).toBeDisabled();
    }
});

test("Embedded pages render every component with GUI-owned actions and labels", async ({ page }) => {
    await openHarness(page, "/extensions/com.vrclearn.discord/ui/main");
    await expect(page.getByRole("heading", { level: 1, name: "Workspace" })).toBeVisible();
    await expect(page.getByRole("definition").first()).toBeVisible();
    await expect(page.getByRole("heading", { level: 2, name: "Discord Presence" })).toBeVisible();
    await expect(page.getByRole("status").filter({ hasText: "Connecting" }).first()).toBeVisible();
    await expect(page.getByRole("progressbar")).toBeVisible();
    await expect(page.getByRole("group").filter({ has: page.getByLabel("Enable presence") })).toBeVisible();
    await expect(page.getByLabel("Enable presence")).toBeChecked();
    await expect(page.getByLabel("Refresh interval seconds")).toHaveValue("15");
    await expect(page.getByLabel("Text file", { exact: true })).toBeVisible();
    await expect(page.getByRole("alert")).toContainText("Choose a project");
    await expect(page.getByRole("columnheader", { name: "Activity" })).toBeVisible();
    await expect(page.getByRole("definition")).toContainText("Editing project");

    await openHarness(page, "/extensions/org.example.mcp-inspector/ui/main");
    const mcp = page.getByRole("region", { name: "Client Inspector" });
    await expect(page.getByRole("heading", { level: 2, name: "Client Inspector" })).toBeVisible();
    await expect(mcp.getByRole("table")).toBeVisible();
    await expect(mcp.getByRole("cell").first()).toContainText("Codex desktop");
    await expect(mcp.getByRole("button", { name: "Refresh" })).toBeVisible();
    await expect(page.getByText("Connection mcp-client-01")).toBeVisible();
});

test("dirty extension form requires host-owned discard confirmation", async ({ page }) => {
    await openHarness(page, "/extensions/com.vrclearn.discord/ui/main");
    await page.getByLabel("Enable presence").uncheck();
    await navigationItem(page, "Settings").click();
    const dialog = page.getByRole("dialog", { name: "Discard unsaved changes?" });
    await expect(dialog).toBeVisible();
    await page.getByRole("button", { name: "Keep editing" }).click();
    await expect(page.getByRole("heading", { level: 2, name: "Discord Presence" })).toBeVisible();
    await navigationItem(page, "Settings").click();
    await expect(dialog).toBeVisible();
    await page.getByRole("button", { name: "Discard changes" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeVisible();
});

test("narrow navigation, dialogs, reduced motion, and light/dark contrast remain usable", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 720 });
    await openHarness(page, "/settings");
    await expect(page.getByRole("button", { name: "Menu" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Close navigation" })).toHaveCount(0);
    const navigation = page.locator("#primary-navigation");
    await expect(navigation).toBeVisible();
    expect((await navigation.boundingBox())?.width).toBe(80);
    expect((await page.locator(".main-content").boundingBox())?.width).toBeGreaterThan(200);
    expect(await hasHorizontalOverflow(page)).toBe(false);
    await expect(page.locator(".main-content")).toHaveCSS("overflow", "hidden");

    await page.setViewportSize({ width: 640, height: 800 });
    expect(await hasHorizontalOverflow(page)).toBe(false);
    await selectSettingsSection(page, "appearance");
    await expect(page.getByRole("combobox", { name: "Language" })).toBeVisible();
    await navigationItem(page, "Projects").click();
    await selectActionMenuItem(page.getByRole("button", { name: "More project creation options" }), page.getByRole("menuitem", { name: "Add existing project", exact: true }));
    await expect(page.getByRole("dialog", { name: "Register this project?" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Confirm" })).toBeVisible();
    expect(await hasHorizontalOverflow(page)).toBe(false);
    await page.keyboard.press("Escape");

    await page.emulateMedia({ reducedMotion: "reduce" });
    const duration = await page.locator("#primary-navigation").evaluate((element) => getComputedStyle(element).transitionDuration);
    expect(seconds(duration)).toBeLessThanOrEqual(0.001);

    for (const theme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme: theme });
        await openHarness(page, "/settings");
        const ratios = await contrastRatios(page);
        expect(ratios.body).toBeGreaterThanOrEqual(4.5);
        expect(ratios.secondary).toBeGreaterThanOrEqual(4.5);
        expect(ratios.action).toBeGreaterThanOrEqual(4.5);
        expect(ratios.error).toBeGreaterThanOrEqual(4.5);
        expect(ratios.focus).toBeGreaterThanOrEqual(3);
    }
});

async function openHarness(page: Page, route: string, state: "ready" | "empty" | "error" | "disconnected" | "loading" | "stale" | "failed" | "cancelled" = "ready") {
    await page.goto(`/browser-harness.html?route=${encodeURIComponent(route)}&state=${state}`);
}

function navigationItem(page: Page, label: string) {
    return page.locator("#primary-navigation md-list-item").filter({
        has: page.locator(".navigation-item-label", { hasText: new RegExp(`^${escapeRegex(label)}$`) })
    });
}

function escapeRegex(value: string) {
    return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

async function selectMaterialOption(select: ReturnType<Page["locator"]>, value: string) {
    await select.evaluate((element, next) => {
        const materialSelect = element as HTMLElement & { select(value: string): void };
        materialSelect.select(next);
        materialSelect.dispatchEvent(new Event("change", { bubbles: true }));
    }, value);
}

async function clickDialogAction(page: Page, title: string, action: string) {
    await expect(page.getByRole("dialog", { name: title })).toBeVisible();
    await page.locator("md-dialog[open]").filter({ has: page.getByRole("heading", { name: title, exact: true }) }).getByRole("button", { name: action, exact: true }).click();
}

async function hasHorizontalOverflow(page: Page): Promise<boolean> {
    return page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1);
}

function seconds(value: string): number {
    const first = value.split(",")[0]?.trim() ?? "0s";
    return first.endsWith("ms") ? Number.parseFloat(first) / 1000 : Number.parseFloat(first);
}

async function contrastRatios(page: Page): Promise<Record<string, number>> {
    return page.evaluate(() => {
        const root = getComputedStyle(document.documentElement);
        const color = (name: string) => parse(root.getPropertyValue(name));
        const ratio = (left: number[], right: number[]) => {
            const luminance = (rgb: number[]) => rgb
                .map((channel) => channel / 255)
                .map((channel) => channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4)
                .reduce((sum, channel, index) => sum + channel * [0.2126, 0.7152, 0.0722][index]!, 0);
            const values = [luminance(left), luminance(right)].sort((a, b) => b - a);
            return (values[0]! + 0.05) / (values[1]! + 0.05);
        };
        function parse(input: string): number[] {
            const hex = input.trim();
            if (/^#[0-9a-f]{6}$/i.test(hex)) return [1, 3, 5].map((index) => Number.parseInt(hex.slice(index, index + 2), 16));
            const match = hex.match(/[\d.]+/g);
            if (match === null || match.length < 3) throw new Error(`Unsupported computed color: ${input}`);
            return match.slice(0, 3).map(Number);
        }
        const surface = color("--surface");
        return {
            body: ratio(color("--on-surface"), surface),
            secondary: ratio(color("--on-surface-variant"), color("--surface-container")),
            action: ratio(color("--primary"), color("--surface-container")),
            error: ratio(color("--error"), color("--surface-container")),
            focus: ratio(color("--primary"), surface)
        };
    });
}
