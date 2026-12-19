import { expect, test, type Page } from "@playwright/test";
import { selectRestoreBackup } from "./restore-project-actions";
import { selectActionMenuItem } from "./material-menu-actions";

test("shared Material foundation renders real controls with React 19 interaction semantics", async ({ page }, testInfo) => {
    await page.goto("/browser-harness.html?material=1");
    const open = page.locator("md-filled-button").filter({ hasText: "Open dialog" });
    const disabled = page.locator("md-filled-tonal-button").filter({ hasText: "Disabled action" });
    await expect(open).toBeVisible();
    await expect(disabled).toHaveAttribute("disabled");
    const tableScroll = page.locator(".desktop-list-viewport");
    await expect(tableScroll).toHaveCSS("isolation", "isolate");
    await expect(tableScroll.locator("thead")).toHaveCSS("position", "sticky");
    await open.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByText("The dialog is hosted by the shared Material foundation.")).toBeVisible();
    const dialog = page.getByRole("dialog");
    const dialogBox = await dialog.boundingBox();
    const close = page.locator("md-text-button").filter({ hasText: "Close" });
    const closeBox = await close.boundingBox();
    expect(dialogBox).not.toBeNull();
    expect(closeBox).not.toBeNull();
    expect(closeBox!.x + closeBox!.width).toBeLessThanOrEqual(dialogBox!.x + dialogBox!.width);
    const dialogHost = page.locator("md-dialog[open]");
    await expect(dialog).toHaveCSS("border-radius", "28px");
    expect(await dialogHost.evaluate((element) => {
        const surface = element.shadowRoot?.querySelector(".container");
        return surface === null || surface === undefined ? null : getComputedStyle(surface).borderRadius;
    })).toBe("28px");
    expect(await dialogHost.evaluate((element) => element.parentElement === document.body)).toBe(true);
    await expect(dialogHost).toHaveCSS("white-space", "normal");
    const dialogContent = dialogHost.locator(":scope > .material-dialog-content");
    await expect(dialogContent).toHaveCSS("box-sizing", "content-box");
    const contentBox = await dialogContent.boundingBox();
    expect(contentBox).not.toBeNull();
    expect(Math.abs(contentBox!.x - dialogBox!.x)).toBeLessThanOrEqual(1);
    expect(Math.abs((contentBox!.x + contentBox!.width) - (dialogBox!.x + dialogBox!.width))).toBeLessThanOrEqual(1);
    const contentWidth = await dialogContent.evaluate((element) => ({ client: element.clientWidth, scroll: element.scrollWidth }));
    expect(contentWidth.scroll).toBeLessThanOrEqual(contentWidth.client);
    const widthEvidence = page.getByTestId("dialog-width-evidence");
    const evidenceBox = await widthEvidence.boundingBox();
    expect(evidenceBox).not.toBeNull();
    expect(evidenceBox!.x).toBeGreaterThanOrEqual(dialogBox!.x + 23);
    expect(evidenceBox!.x + evidenceBox!.width).toBeLessThanOrEqual(dialogBox!.x + dialogBox!.width - 23);
    expect(evidenceBox!.height).toBeGreaterThan(20);
    await close.click();
    await expect(page.getByText("The dialog is hosted by the shared Material foundation.")).toBeHidden();

    await expect(page.getByRole("button", { name: "Project evidence" })).toBeVisible();
    const iconButton = page.locator("md-icon-button").first();
    const icon = iconButton.locator(".alcomd-icon");
    await expect(icon).toHaveAttribute("aria-hidden", "true");
    await expect(icon).toHaveAttribute("data-filled", "false");
    const lightColors = await icon.evaluate((element) => {
        const style = getComputedStyle(element);
        return { fill: getComputedStyle(element.querySelector("svg")!).fill, foreground: style.color };
    });
    expect(lightColors.fill).toBe(lightColors.foreground);
    await expect(icon).toHaveJSProperty("tagName", "MD-ICON");
    await expect(icon.locator("svg > path")).toHaveCount(1);
    expect(await icon.evaluate((element) => getComputedStyle(element).webkitMaskImage)).toBe("none");
    await expect(icon).toHaveAttribute("data-optical-size", "24");
    await page.locator("html").evaluate((element) => { element.dataset.appearance = "dark"; });
    const darkColors = await icon.evaluate((element) => {
        const style = getComputedStyle(element);
        return { fill: getComputedStyle(element.querySelector("svg")!).fill, foreground: style.color };
    });
    expect(darkColors.fill).toBe(darkColors.foreground);
    expect(darkColors.fill).not.toBe(lightColors.fill);
    await expect(page.locator("md-outlined-text-field")).toHaveJSProperty("label", "Project name");
    const textField = page.locator("md-outlined-text-field md-outlined-field");
    await expect(textField.locator(".container-overflow")).toHaveCSS("border-radius", "12px");
    await page.locator("md-outlined-text-field").screenshot({ path: testInfo.outputPath("rounded-input.png") });
    await expect(page.locator("md-filled-select")).toHaveJSProperty("label", "");
    await expect(page.getByRole("combobox", { name: "Project type", exact: true })).toBeVisible();
    await expect(page.locator("md-filled-select")).toHaveCSS("height", "40px");
    const selectField = page.locator("md-filled-select md-filled-field");
    await expect(selectField.locator(".container-overflow")).toHaveCSS("border-radius", "9999px");
    await expect(selectField.locator(".background")).toHaveCSS("border-radius", "9999px");
    await expect(selectField.locator(".label.floating")).toBeHidden();
    await page.getByRole("combobox", { name: "Project type", exact: true }).click();
    const selectMenu = page.locator("md-filled-select md-menu .menu");
    await expect(selectMenu).toBeVisible();
    await expect(selectMenu).toHaveCSS("border-radius", "12px");
    await page.keyboard.press("Escape");
    await expect(selectMenu).toBeHidden();
    await expect(page.locator("md-switch")).toHaveJSProperty("selected", true);
    await expect(page.locator("md-checkbox")).toHaveJSProperty("checked", false);
    await page.locator("md-checkbox").click();
    await expect(page.locator("md-checkbox")).toHaveJSProperty("checked", true);
    await expect(page.locator("md-linear-progress")).toHaveJSProperty("value", 0.62);
});

test("Core and extension pages share Material controls and the same MD3 theme source", async ({ page }) => {
    await openHarness(page, "/projects");
    const projectsHeader = page.locator(".page-header");
    await expect(projectsHeader.getByRole("button", { name: "Refresh all projects", exact: true })).toBeVisible();
    await expect(projectsHeader.locator('[data-icon-name="refresh"]')).toHaveCount(1);
    const corePrimary = await page.locator("html").evaluate((element) => getComputedStyle(element).getPropertyValue("--md-sys-color-primary").trim());

    await openHarness(page, "/extensions/org.example.mcp-inspector/ui/main");
    await expect(page.getByRole("region", { name: "Client Inspector" }).locator("md-filled-tonal-button").filter({ hasText: "Refresh" })).toBeVisible();
    const pagePrimary = await page.locator("html").evaluate((element) => getComputedStyle(element).getPropertyValue("--md-sys-color-primary").trim());
    expect(pagePrimary).toBe(corePrimary);
});

for (const kind of ["controlled", "conditional"] as const) {
    test(`dialog content and dimensions survive the ${kind} close animation`, async ({ page }) => {
        await page.emulateMedia({ reducedMotion: "no-preference" });
        if (kind === "controlled") {
            await page.goto("/browser-harness.html?material=1");
            await page.getByRole("button", { name: "Open dialog", exact: true }).click();
        } else {
            await page.goto("/browser-harness.html?route=/resources/repositories");
            await selectActionMenuItem(page.getByRole("button", { name: "Repository list actions", exact: true }), page.getByRole("menuitem", { name: "Import list", exact: true }));
        }
        const host = page.locator("md-dialog[open]");
        await expect(host).toHaveJSProperty("quick", false);
        const lifecycle = await host.evaluateHandle((element) => {
            const native = element.shadowRoot!.querySelector("dialog")!;
            const content = element.querySelector<HTMLElement>(".material-dialog-content")!;
            const measure = () => ({ open: native.open, content: content.textContent, height: native.offsetHeight });
            const before = measure();
            let animations: Animation[] = [];
            const closing = new Promise<ReturnType<typeof measure>>((resolve) => {
                element.addEventListener("close", () => {
                    queueMicrotask(() => {
                        animations = Array.from(element.shadowRoot!.querySelectorAll("*")).flatMap((node) => node.getAnimations());
                        for (const animation of animations) animation.pause();
                        requestAnimationFrame(() => resolve(measure()));
                    });
                }, { once: true });
            });
            return { before, closing, finish: () => animations.forEach((animation) => animation.finish()) };
        });
        try {
            await host.getByRole("button", { name: kind === "controlled" ? "Close" : "Cancel", exact: true }).click();
            const before = await lifecycle.evaluate((state) => state.before);
            expect(await lifecycle.evaluate((state) => state.closing)).toEqual(before);
            await lifecycle.evaluate((state) => state.finish());
            await expect(host).toHaveCount(0);
        } finally {
            await lifecycle.dispose();
        }
    });
}

test("v3-density Material navigation keeps one offline Rounded icon across selection state", async ({ page }) => {
    const remoteFontRequests: string[] = [];
    page.on("request", (request) => {
        if (/fonts\.(?:googleapis|gstatic)\.com/.test(request.url())) remoteFontRequests.push(request.url());
    });
    await openHarness(page, "/projects");

    const navigation = page.locator("#primary-navigation");
    await expect(navigation.locator("md-list")).toHaveCount(2);
    await expect(navigation.locator("md-list-item")).toHaveCount(7);
    await expect(navigation.locator(".navigation-item .alcomd-icon")).toHaveCount(7);
    await expect(navigationItem(page, "Logs")).toBeVisible();
    await expect(navigationItem(page, "Projects")).toBeVisible();
    await expect(navigationItem(page, "Resources")).toBeVisible();
    await expect(navigation.locator("nav[aria-label='Utilities']")).toBeVisible();
    await expect(navigation.locator(".navigation-list--footer .navigation-item")).toHaveCount(3);
    await expect(navigation.locator(".navigation-list--footer .navigation-item-label").last()).toHaveText("About");
    await expect(navigation.locator(".navigation-list--footer .navigation-item-meta").last()).toHaveText("4.0.0-alpha.0");

    const projects = navigationItem(page, "Projects");
    const packages = navigationItem(page, "Resources");
    await expect(projects.locator(".alcomd-icon")).toHaveAttribute("aria-hidden", "true");
    await expect(projects.locator(".alcomd-icon")).toHaveAttribute("data-filled", "false");
    await expect(packages.locator(".alcomd-icon")).toHaveAttribute("data-filled", "false");
    const selectedIconUrl = await projects.locator(".alcomd-icon").evaluate((element) => element.querySelector("path")?.getAttribute("d"));
    await packages.click();
    await projects.click();
    expect(await projects.locator(".alcomd-icon").evaluate((element) => element.querySelector("path")?.getAttribute("d"))).toBe(selectedIconUrl);
    const projectsBox = await projects.boundingBox();
    const projectsIconBox = await projects.locator(".alcomd-icon").boundingBox();
    const projectsLabel = projects.locator(".navigation-item-label");
    const projectsLabelBox = await projectsLabel.boundingBox();
    const navigationBox = await navigation.boundingBox();
    expect(projectsBox).not.toBeNull();
    expect(projectsIconBox).not.toBeNull();
    expect(projectsLabelBox).not.toBeNull();
    expect(navigationBox).not.toBeNull();
    expect(projectsBox?.height).toBe(48);
    expect(projectsIconBox?.width).toBe(24);
    await expect(projects.locator(".alcomd-icon")).toHaveJSProperty("tagName", "MD-ICON");
    await expect(projects.locator(".alcomd-icon")).toHaveAttribute("data-optical-size", "24");
    expect((projectsBox?.x ?? 0) - (navigationBox?.x ?? 0)).toBe(12);
    expect((projectsIconBox?.x ?? 0) - (navigationBox?.x ?? 0)).toBe(28);
    expect((projectsLabelBox?.x ?? 0) - ((projectsIconBox?.x ?? 0) + (projectsIconBox?.width ?? 0))).toBe(12);
    await expect(projects).toHaveCSS("border-radius", "9999px");
    await expect(projects).toHaveCSS("margin-top", "0px");
    await expect(projectsLabel).toHaveCSS("font-size", "14px");
    await expect(projectsLabel).toHaveCSS("line-height", "20px");
    await expect(projectsLabel).toHaveCSS("font-weight", "500");
    await expect(packages.locator(".navigation-item-label")).toHaveCSS("font-weight", "500");
    expect((await packages.boundingBox())!.y - ((projectsBox?.y ?? 0) + (projectsBox?.height ?? 0))).toBe(4);
    await expect(projects.locator("md-ripple")).toHaveCount(1);
    await expect(projects.locator("md-focus-ring")).toHaveCount(1);
    await expect(packages.locator("md-ripple")).toHaveCount(1);
    await expect(packages.locator("md-focus-ring")).toHaveCount(1);
    await packages.focus();
    await expect(packages.locator("md-focus-ring")).toHaveJSProperty("visible", true);
    expect(remoteFontRequests).toEqual([]);
});

test("Projects creation split button groups add and restore with distinct actions and focus", async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1180, height: 760 });
    await openHarness(page, "/projects");
    const primary = page.locator(".alcomd-split-button-primary").getByRole("button", { name: "Create project", exact: true });
    const toggle = page.getByRole("button", { name: "More project creation options", exact: true });
    await expect(primary).toBeVisible();
    await expect(toggle).toBeVisible();
    const first = await page.locator(".alcomd-split-button-primary").boundingBox();
    const second = await page.locator(".alcomd-split-button-menu").boundingBox();
    expect(first).not.toBeNull();
    expect(second).not.toBeNull();
    expect(second!.x - first!.x - first!.width).toBeCloseTo(2, 1);
    expect(first!.y).toBe(second!.y);
    expect(first!.height).toBe(40);
    expect(second!.width).toBe(40);
    expect(second!.x + second!.width).toBeLessThanOrEqual(1180);
    await expect(page.locator(".alcomd-split-button-primary")).toHaveCSS("border-start-end-radius", "8px");
    await expect(page.locator(".alcomd-split-button-primary")).toHaveCSS("border-end-end-radius", "8px");
    await expect(page.locator(".alcomd-split-button-menu")).toHaveCSS("border-start-start-radius", "8px");
    await expect(page.locator(".alcomd-split-button-menu")).toHaveCSS("border-end-start-radius", "8px");
    await expect(page.locator(".alcomd-split-button-primary")).toHaveCSS("border-start-start-radius", "20px");
    await expect(page.locator(".alcomd-split-button-menu")).toHaveCSS("border-start-end-radius", "20px");
    await expect(page.locator(".alcomd-split-button-menu")).toHaveCSS("border-inline-start-width", "0px");
    const primaryBackground = page.locator(".alcomd-split-button-primary .background");
    const menuBackground = page.locator(".alcomd-split-button-menu .background");
    await page.mouse.move(0, 0);
    const painted = await page.locator(".alcomd-split-button").screenshot({ path: testInfo.outputPath("split-button-painted-background.png") });
    const colors = await page.evaluate(async ({ png, primaryWidth, menuLeft }) => {
        const image = new Image();
        image.src = `data:image/png;base64,${png}`;
        await image.decode();
        const canvas = document.createElement("canvas");
        canvas.width = image.width; canvas.height = image.height;
        const context = canvas.getContext("2d")!;
        context.drawImage(image, 0, 0);
        const color = (x: number, y: number) => [...context.getImageData(Math.round(x), y, 1, 1).data];
        return {
            primaryCorner: color(primaryWidth - 1, 0),
            menuCorner: color(menuLeft + 1, 0),
            gap: color(primaryWidth + 1, 20),
            body: color(primaryWidth - 10, 20)
        };
    }, { png: painted.toString("base64"), primaryWidth: first!.width, menuLeft: second!.x - first!.x });
    // Used radii can be scaled down even while getComputedStyle still reports 8px.
    // Sample the top corner cutouts outside the anti-aliased curve; fractional
    // button widths depend on the installed font and can move that edge by a pixel.
    // Both inner corner cutouts must actually paint the same background as the gap.
    expect(colors.primaryCorner).toEqual(colors.gap);
    expect(colors.menuCorner).toEqual(colors.gap);
    expect(colors.body).not.toEqual(colors.gap);
    await expect(primaryBackground).toHaveCSS("border-top-right-radius", "8px");
    await expect(primaryBackground).toHaveCSS("border-bottom-right-radius", "8px");
    await expect(menuBackground).toHaveCSS("border-top-left-radius", "8px");
    await expect(menuBackground).toHaveCSS("border-bottom-left-radius", "8px");
    await expect(page.locator(".projects-toolbar").getByRole("button", { name: "Register project", exact: true })).toHaveCount(0);
    await expect(page.locator(".projects-toolbar").getByRole("button", { name: "Restore project", exact: true })).toHaveCount(0);
    await primary.click();
    await expect(page.getByRole("dialog", { name: "Create project", exact: true })).toBeVisible();
    await page.locator("md-dialog[open]").getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(primary).toBeFocused();
    await toggle.focus();
    await page.keyboard.press("ArrowDown");
    await expect(toggle).toHaveAttribute("aria-expanded", "true");
    await expect(page.getByRole("menuitem")).toHaveCount(2);
    await expect(page.getByRole("menuitem").nth(0)).toHaveAccessibleName("Add existing project");
    await expect(page.getByRole("menuitem").nth(1)).toHaveAccessibleName("Restore from backup");
    await expect(page.locator(".alcomd-split-button-options .menu.open")).not.toHaveClass(/animating/);
    await expect(page.locator(".alcomd-split-button-options .menu")).toHaveCSS("border-radius", "12px");
    for (const item of await page.locator(".alcomd-split-button-options > md-menu-item").all()) {
        expect((await item.boundingBox())!.height).toBe(40);
    }
    await page.screenshot({ path: testInfo.outputPath("projects-creation-menu.png"), animations: "disabled" });
    const menuClosed = await page.locator(".alcomd-split-button-options").evaluateHandle((element) => ({
        event: new Promise<void>((resolve) => element.addEventListener("closed", () => resolve(), { once: true }))
    }));
    await page.keyboard.press("Escape");
    await menuClosed.evaluate((value) => value.event);
    await menuClosed.dispose();
    await expect(toggle).toBeFocused();
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    await selectRestoreBackup(page);
    await expect(page.getByRole("dialog", { name: "Restore project", exact: true })).toBeVisible();
    await page.locator("md-dialog[open]").getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(toggle).toBeFocused();
});

test("DesktopList sorting and button themes do not change header typography", async ({ page }) => {
    await openHarness(page, "/projects");
    await page.evaluate(() => document.documentElement.style.setProperty("--md-text-button-label-text-size", "28px"));
    await expect(page.locator(".projects-toolbar md-text-button")).toHaveCSS("font-size", "28px");
    const table = page.getByRole("table", { name: "Projects", exact: true });
    for (const header of await table.getByRole("columnheader").all()) {
        await expect(header).toHaveCSS("font-size", "14px");
        await expect(header).toHaveCSS("line-height", "20px");
        const sort = header.locator("md-text-button");
        if (await sort.count() > 0) {
            await expect(sort).toHaveCSS("font-size", "14px");
            await expect(sort).toHaveCSS("line-height", "20px");
        }
    }
    const type = table.getByRole("columnheader", { name: "Type", exact: true });
    for (const direction of ["ascending", "descending"]) {
        await type.getByRole("button", { name: "Type", exact: true }).click();
        await expect(type).toHaveAttribute("aria-sort", direction);
        await expect(type.locator(".desktop-list-sort-icon")).toHaveCSS("visibility", "visible");
        await expect(type.locator("md-text-button")).toHaveCSS("font-size", "14px");
        await expect(type.locator("md-text-button")).toHaveCSS("font-weight", "500");
    }
});

test("Projects table aligns all edges with its viewport and grid tools while retaining row spacing", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 600 });
    await page.goto("/browser-harness.html?route=/projects&projectGrid=1");
    const table = page.locator(".projects-list");
    const viewport = page.locator(".projects-content .desktop-list-viewport");
    await expect(table.locator("tbody > tr")).toHaveCount(7);
    const head = table.locator("thead");
    await expect(viewport).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    await expect(head).not.toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    const headBox = (await head.boundingBox())!;
    const viewportBox = (await viewport.boundingBox())!;
    const firstRow = (await table.locator("tbody > tr").first().boundingBox())!;
    expect(headBox.y).toBeCloseTo(viewportBox.y, 1);
    expect((await head.locator("tr > :first-child").boundingBox())!.x).toBeCloseTo(viewportBox.x, 1);
    expect(firstRow.y - headBox.y - headBox.height).toBe(2);
    await viewport.evaluate((element) => {
        element.scrollTop = element.scrollHeight;
        element.scrollLeft = element.scrollWidth;
    });
    await expect.poll(() => viewport.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
    await expect.poll(() => viewport.evaluate((element) => element.scrollLeft)).toBeGreaterThan(0);
    expect((await head.boundingBox())!.y).toBeCloseTo(viewportBox.y, 1);
    const last = (await table.locator("tbody > tr:last-child > :last-child").boundingBox())!;
    expect(last.y + last.height).toBeCloseTo(viewportBox.y + viewportBox.height, 1);
    // Scroll extents are integer pixels, while column widths may be fractional.
    expect(Math.abs(last.x + last.width - viewportBox.x - viewportBox.width)).toBeLessThanOrEqual(1);

    await page.getByRole("button", { name: "List view", exact: true }).click();
    const gridTools = page.locator(".projects-secondary-toolbar");
    await expect(gridTools).toBeVisible();
    const gridTop = (await gridTools.boundingBox())!.y;
    expect(headBox.y).toBeCloseTo(gridTop, 1);
    await page.getByRole("button", { name: "Grid view", exact: true }).click();
    await expect(table).toBeVisible();
    expect((await head.boundingBox())!.y).toBeCloseTo(gridTop, 1);
});

test("Projects toolbar uses semantic Material icons without replacing clear action labels", async ({ page }) => {
    await page.addInitScript(() => {
        Date.now = () => 1_700_000_120_000;
    });
    await openHarness(page, "/projects");
    const main = page.getByRole("main");
    const toolbar = main.locator(".projects-toolbar");
    await expect(toolbar.getByRole("button", { name: "Refresh all projects", exact: true })).toBeVisible();
    await expect(toolbar.locator('md-icon-button [data-icon-name="refresh"]')).toHaveCount(1);
    const viewToggle = main.locator(".projects-toolbar md-text-button").filter({ hasText: "List view" });
    await expect(main.getByRole("button", { name: "List view", exact: true })).toBeVisible();
    await expect(viewToggle.locator('.alcomd-icon[slot="icon"]')).toHaveAttribute("data-icon-name", "view_list");
    const createProject = main.locator(".projects-toolbar .alcomd-split-button-primary");
    for (const action of [viewToggle, createProject]) {
        await expect(action).toHaveCSS("height", "40px");
    }
    await expect(viewToggle.locator('.alcomd-icon[slot="icon"]')).toBeVisible();
    await expect(main.locator('.projects-search > .alcomd-icon[slot="leading-icon"]')).toBeVisible();
    const search = main.locator("md-filled-text-field.projects-search");
    await expect(search).toHaveJSProperty("placeholder", "Search...");
    await expect(main.locator(".projects-secondary-toolbar")).toHaveCount(0);
    await expect(main.getByRole("columnheader", { name: "Packages" })).toHaveCount(0);
    const addedHeader = main.getByRole("columnheader", { name: "Added" });
    await expect(addedHeader).toHaveAttribute("aria-sort", "none");
    await expect(main.getByRole("cell", { name: "2023-07-22" })).toBeVisible();
    await expect(main.getByRole("cell", { name: "2 minutes ago" })).toBeVisible();
    const typeHeader = main.getByRole("columnheader", { name: "Type" });
    const unityHeader = main.getByRole("columnheader", { name: "Unity" });
    const projectHeader = main.getByRole("columnheader", { name: "Project" });
    const actionsHeader = main.getByRole("columnheader", { name: "Actions" });
    const modifiedHeader = main.getByRole("columnheader", { name: "Last modified" });
    await expect(modifiedHeader).toHaveAttribute("aria-sort", "descending");
    const firstRow = main.locator(".projects-list tbody tr").first();
    const typeLine = firstRow.locator(".project-type--table > span:last-child");
    const unityCell = firstRow.locator("td").nth(2);
    const textBox = (element: Element) => {
        const range = document.createRange();
        range.selectNodeContents(element);
        const box = range.getBoundingClientRect();
        return { height: box.height, y: box.y };
    };
    const typeTextBox = await typeLine.evaluate(textBox);
    const unityTextBox = await unityCell.evaluate(textBox);
    expect(Math.abs(typeTextBox.y - unityTextBox.y)).toBeLessThanOrEqual(1);
    expect(Math.abs(typeTextBox.height - unityTextBox.height)).toBeLessThanOrEqual(1);
    await expect(firstRow.locator(".project-type--table > .alcomd-icon")).toHaveCSS("width", "24px");
    await expect(firstRow.locator(".project-type--table > .alcomd-icon")).toHaveCSS("height", "24px");
    const intrinsicColumnWidths = await Promise.all([typeHeader, unityHeader, addedHeader, modifiedHeader].map(async (header) => (await header.boundingBox())?.width));
    const projectWidth = (await projectHeader.boundingBox())?.width ?? 0;
    const actionsColumnWidth = (await actionsHeader.boundingBox())?.width ?? 0;
    await logProjectTableDiagnostics(page, "before-resize", { projectWidth, intrinsicColumnWidths, actionsColumnWidth });
    const initialLayout = await main.locator(".projects-list").evaluate((table) => ({
        windowWidth: innerWidth,
        tableWidth: table.getBoundingClientRect().width,
        viewportWidth: table.closest(".desktop-list-viewport")!.getBoundingClientRect().width
    }));
    // Installed fallback fonts can keep the table wider than a 1440px window.
    // Add the overflow first so this comparison actually has space to distribute.
    const wideWindowWidth = Math.ceil(initialLayout.windowWidth + Math.max(0, initialLayout.tableWidth - initialLayout.viewportWidth)) + 160;
    await page.setViewportSize({ width: wideWindowWidth, height: 720 });
    expect(await main.locator(".desktop-list-viewport").evaluate((viewport) => viewport.getBoundingClientRect().width)).toBeGreaterThan(initialLayout.tableWidth);
    const wideColumnWidths = await Promise.all([typeHeader, unityHeader, addedHeader, modifiedHeader].map(async (header) => (await header.boundingBox())?.width));
    const wideProjectWidth = (await projectHeader.boundingBox())?.width ?? 0;
    const wideActionsColumnWidth = (await actionsHeader.boundingBox())?.width ?? 0;
    try {
        expect(wideColumnWidths).toEqual(intrinsicColumnWidths);
        expect(wideActionsColumnWidth).toBe(actionsColumnWidth);
        expect(wideProjectWidth).toBeGreaterThan(projectWidth);
    } finally {
        await logProjectTableDiagnostics(page, "after-resize", { projectWidth, intrinsicColumnWidths, actionsColumnWidth, wideProjectWidth, wideColumnWidths, wideActionsColumnWidth });
    }
    const rowActions = main.locator(".project-row-actions");
    const openUnity = rowActions.locator("md-filled-button.project-open-unity-action");
    const favorite = rowActions.locator("md-icon-button.project-favorite-action");
    const manage = rowActions.locator("md-filled-tonal-button").filter({ hasText: "Manage" });
    const backups = rowActions.locator("md-filled-tonal-button").filter({ hasText: "Backups" });
    const moreActions = rowActions.locator("md-icon-button.project-more-actions");
    for (const action of [favorite, openUnity, manage, backups, moreActions]) {
        await expect(action).toHaveCSS("height", "40px");
    }
    await expect(rowActions).toHaveCSS("gap", "4px");
    await expect(openUnity).toHaveCSS("padding-inline-start", "16px");
    await expect(openUnity).toHaveCSS("padding-inline-end", "24px");
    await expect(openUnity).toHaveJSProperty("trailingIcon", false);
    const openUnityIcon = openUnity.locator('.alcomd-icon[data-icon-name="play_arrow"][slot="icon"]');
    await expect(openUnity.locator('.alcomd-icon[slot="icon"]')).toHaveCount(1);
    await expect(openUnityIcon).toHaveCSS("width", "18px");
    await expect(openUnityIcon).toHaveCSS("height", "18px");
    await expect(openUnityIcon).toHaveAttribute("data-icon-name", "play_arrow");
    await expect(openUnityIcon).toHaveAttribute("data-optical-size", "24");
    await expect(openUnityIcon.locator("svg")).toHaveCSS("width", "18px");
    await expect(openUnityIcon.locator("svg")).toHaveAttribute("viewBox", "0 -960 960 960");
    // The official component token, not a facade slot special case, controls icon size.
    await openUnity.evaluate((element) => (element as HTMLElement).style.setProperty("--md-filled-button-icon-size", "22px"));
    await expect(openUnityIcon).toHaveCSS("width", "22px");
    await expect(openUnityIcon.locator("svg")).toHaveCSS("width", "22px");
    await openUnity.evaluate((element) => (element as HTMLElement).style.removeProperty("--md-filled-button-icon-size"));
    await expect(openUnityIcon).toHaveCSS("width", "18px");
    for (const action of [manage, backups]) {
        await expect(action).toHaveCSS("padding-inline-start", "24px");
        await expect(action).toHaveCSS("padding-inline-end", "24px");
    }
    await expect(favorite).toHaveCSS("width", "40px");
    await expect(moreActions).toHaveCSS("width", "40px");
    const actionsWidth = (await rowActions.boundingBox())?.width;
    const openUnityWidth = (await openUnity.boundingBox())?.width;
    await openUnity.click();
    await expect(openUnity).toContainText("Open Unity");
    await expect(openUnity).not.toContainText("Opening…");
    expect((await openUnity.boundingBox())?.width).toBe(openUnityWidth);
    expect((await rowActions.boundingBox())?.width).toBe(actionsWidth);
    await expect(openUnity).toContainText("Open Unity");
    await page.setViewportSize({ width: 1180, height: 720 });
    const narrowScroll = main.locator(".desktop-list-viewport");
    const narrowProjectWidth = (await projectHeader.boundingBox())?.width ?? 0;
    const narrowActionsBox = await rowActions.boundingBox();
    const narrowScrollBox = await narrowScroll.boundingBox();
    const narrowActionsHeaderBox = await actionsHeader.boundingBox();
    expect(narrowProjectWidth).toBeLessThan(wideProjectWidth);
    expect(narrowProjectWidth).toBeGreaterThanOrEqual(179);
    expect((await rowActions.boundingBox())?.width).toBe(actionsWidth);
    expect((narrowActionsBox?.x ?? 0) + (narrowActionsBox?.width ?? 0)).toBeLessThanOrEqual((narrowScrollBox?.x ?? 0) + (narrowScrollBox?.width ?? 0) + 1);
    expect(Math.abs(((narrowActionsHeaderBox?.x ?? 0) + (narrowActionsHeaderBox?.width ?? 0)) - ((narrowScrollBox?.x ?? 0) + (narrowScrollBox?.width ?? 0)))).toBeLessThanOrEqual(1);
    await expect(actionsHeader).toHaveCSS("position", "sticky");
    await expect(moreActions).toHaveJSProperty("ariaLabel", "More actions for <private-project>");
    const moreIcon = moreActions.locator(".alcomd-icon");
    await expect(moreIcon).toBeVisible();
    await expect(moreIcon).toHaveCSS("width", "24px");
    await expect(moreIcon).toHaveCSS("height", "24px");
    await expect(moreIcon).toHaveAttribute("data-icon-name", "more_vert");
    await expect(moreIcon).toHaveAttribute("data-optical-size", "24");
    await expect(moreIcon).toHaveJSProperty("tagName", "MD-ICON");
    await moreActions.click();
    const projectMenu = rowActions.locator("md-menu");
    await expect(projectMenu).toHaveJSProperty("open", true);
    await expect(projectMenu.locator(".menu")).toHaveCSS("border-radius", "12px");
    const openDirectory = projectMenu.locator("md-menu-item").filter({ hasText: "Open Project Directory" });
    const copyProject = projectMenu.locator("md-menu-item").filter({ hasText: "Copy Project" });
    await expect(openDirectory).toHaveJSProperty("disabled", false);
    await expect(copyProject).toHaveJSProperty("disabled", false);
    await expect(openDirectory.getByRole("menuitem", { name: "Open Project Directory" })).toBeVisible();
    await expect(copyProject.getByRole("menuitem", { name: "Copy Project" })).toBeVisible();
    await copyProject.getByRole("menuitem", { name: "Copy Project" }).click();
    const copyDialog = page.getByRole("dialog", { name: "Copy project" });
    const copyDialogHost = page.locator("md-dialog[open]");
    await expect(copyDialog).toBeVisible();
    await expect(projectMenu).toHaveCount(0);
    expect(await copyDialogHost.evaluate((element) => element.parentElement === document.body)).toBe(true);
    await expect(copyDialogHost).toHaveCSS("white-space", "normal");
    const copyReviewWidth = await copyDialogHost.locator(".project-copy-review").evaluate((element) => ({ client: element.clientWidth, scroll: element.scrollWidth }));
    expect(copyReviewWidth.scroll).toBeLessThanOrEqual(copyReviewWidth.client);
    await copyDialogHost.getByRole("button", { name: /Choose/ }).click();
    await expect(copyDialogHost.locator("md-outlined-text-field").nth(1)).toHaveJSProperty("value", "C:\\Fixture\\Avatar");
    await page.getByRole("button", { name: "Review copy" }).click();
    await expect(page.getByText(/C:\\Fixture\\Avatar/)).toBeVisible();
    await page.getByRole("button", { name: "Start copy" }).click();
    await expect(page.getByText("Task completed.", { exact: true })).toBeVisible({ timeout: 3_000 });
    await page.getByRole("button", { name: "Close" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Projects" })).toBeVisible();
    await moreActions.click();
    const removeProject = projectMenu.getByRole("menuitem", { name: "Remove Project" });
    await expect(removeProject).toBeVisible();
    const errorColor = await removeProject.evaluate((element) => getComputedStyle(element).getPropertyValue("--md-sys-color-error").trim());
    expect(errorColor).not.toBe("");
    await expect(removeProject).toHaveCSS("--md-menu-item-label-text-color", errorColor);
    await removeProject.click();
    const removeDialog = page.getByRole("dialog", { name: "Remove this project?" });
    await expect(removeDialog).toBeVisible();
    await expect(page.getByRole("button", { name: "Remove from list" })).toBeVisible();
    await page.getByRole("button", { name: "Delete Project Directory…" }).click();
    const deleteDialog = page.getByRole("dialog", { name: "Permanently delete project directory?" });
    await expect(page.getByText(/does not use the Recycle Bin or Trash/)).toBeVisible();
    await expect(page.getByText(/No automatic backup will be created/)).toBeVisible();
    await expect(page.getByText("C:\\Projects\\Sample", { exact: true })).toBeVisible();
    await expect(page.getByText(/Unity writer observation:.*not observed/)).toBeVisible();
    const permanentDelete = page.getByRole("button", { name: "Permanently delete" });
    await expect(permanentDelete).toBeDisabled();
    const confirmation = page.getByRole("textbox", { name: "Confirm project directory name" });
    await confirmation.focus();
    await expect(confirmation).toBeFocused();
    await page.keyboard.type("Sample");
    await expect(permanentDelete).toBeEnabled();
    await expect(page.getByRole("button", { name: /cancel deletion/i })).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(deleteDialog).not.toBeVisible();
    const modifiedButton = modifiedHeader.getByRole("button", { name: "Last modified" });
    const modifiedControl = modifiedHeader.locator("md-text-button");
    const modifiedLabel = modifiedControl.locator(".desktop-list-sort-label");
    expect(await modifiedLabel.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
    const headerBox = await modifiedHeader.boundingBox();
    const buttonBox = await modifiedControl.boundingBox();
    expect(headerBox).not.toBeNull();
    expect(buttonBox).not.toBeNull();
    expect(Math.abs((headerBox?.x ?? 0) - (buttonBox?.x ?? 0))).toBeLessThanOrEqual(1);
    expect(Math.abs((headerBox?.width ?? 0) - (buttonBox?.width ?? 0))).toBeLessThanOrEqual(1);
    expect(Math.abs((headerBox?.height ?? 0) - (buttonBox?.height ?? 0))).toBeLessThanOrEqual(1);
    const sortContentBox = await modifiedControl.locator(".desktop-list-sort-content").boundingBox();
    expect(Math.abs(((sortContentBox?.x ?? 0) - (headerBox?.x ?? 0)) - 12)).toBeLessThanOrEqual(1);
    const sortIconBox = await modifiedControl.locator(".desktop-list-sort-icon").boundingBox();
    const sortLabelBox = await modifiedControl.locator(".desktop-list-sort-label").boundingBox();
    expect(sortContentBox?.height).toBe(20);
    expect(sortLabelBox?.height).toBe(20);
    await expect(modifiedControl.locator(".desktop-list-sort-content")).toHaveCSS("position", "absolute");
    await expect(modifiedControl.locator(".desktop-list-sort-label")).toHaveCSS("line-height", "20px");
    expect(sortIconBox?.width).toBe(20);
    expect(sortIconBox?.height).toBe(20);
    expect(Math.abs(((sortIconBox?.y ?? 0) + (sortIconBox?.height ?? 0) / 2) - ((sortLabelBox?.y ?? 0) + (sortLabelBox?.height ?? 0) / 2))).toBeLessThanOrEqual(1);
    const inactiveTypeControl = typeHeader.locator("md-text-button");
    const inactiveTypeContent = inactiveTypeControl.locator(".desktop-list-sort-content");
    const inactiveTypeLabel = inactiveTypeControl.locator(".desktop-list-sort-label");
    const inactiveTypeContentBox = await inactiveTypeContent.boundingBox();
    const inactiveTypeHeaderBox = await typeHeader.boundingBox();
    const inactiveTypeLabelBox = await inactiveTypeLabel.boundingBox();
    expect(Math.abs(((inactiveTypeContentBox?.x ?? 0) - (inactiveTypeHeaderBox?.x ?? 0)) - 12)).toBeLessThanOrEqual(1);
    expect(Math.abs(((inactiveTypeLabelBox?.x ?? 0) - (inactiveTypeContentBox?.x ?? 0)) - 24)).toBeLessThanOrEqual(1);
    const inactiveTypeIcon = inactiveTypeControl.locator(".desktop-list-sort-icon");
    await expect(inactiveTypeIcon).toHaveCount(1);
    await expect(inactiveTypeIcon).toHaveCSS("visibility", "hidden");
    await expect(main.locator(".desktop-list tbody td").first()).toHaveCSS("white-space", "nowrap");
    await expect(main.locator(".desktop-list tbody td").first()).toHaveCSS("text-overflow", "ellipsis");
    await modifiedButton.click();
    await expect(modifiedHeader).toHaveAttribute("aria-sort", "ascending");
    await main.getByRole("button", { name: "List view" }).click();
    await expect(main.getByRole("button", { name: "Grid view", exact: true })).toBeVisible();
    await expect(viewToggle.locator('.alcomd-icon[slot="icon"]')).toHaveAttribute("data-icon-name", "grid_view");
    const sort = main.locator("md-filled-select.projects-sort");
    await expect(sort).toHaveJSProperty("value", "modified");
    await expect(main.getByRole("combobox", { name: "Sort by" })).toContainText("Last modified");
    await expect(main.locator(".projects-secondary-toolbar md-icon-button > .alcomd-icon")).toBeVisible();
    await expect(main.getByRole("button", { name: "Create project", exact: true })).toBeVisible();
    expect((await search.boundingBox())?.height).toBe(40);
    expect((await sort.boundingBox())?.height).toBe(40);
    await main.getByRole("button", { name: "Grid view" }).click();
    await expect(main.locator(".projects-secondary-toolbar")).toHaveCount(0);
    await expect(main.getByRole("columnheader", { name: "Last modified" })).toHaveAttribute("aria-sort", "ascending");
    await addedHeader.getByRole("button", { name: "Added" }).click();
    await expect(addedHeader).toHaveAttribute("aria-sort", "descending");
});

test("Project Unity selector preserves the header row with wider font metrics", async ({ page }) => {
    await openHarness(page, "/projects/00000000-0000-4000-8000-000000000101");
    const selector = page.locator(".project-unity-version");
    await selector.evaluate((element) => (element as HTMLElement).style.setProperty("--md-filled-select-text-field-input-text-font", "monospace"));
    await expect(page.getByRole("combobox", { name: "Unity version", exact: true })).toBeVisible();
    await expect(selector).toHaveJSProperty("displayText", "Unity 2022.3.22f1");
    await expect(selector).toHaveCSS("height", "40px");
    await expect(page.locator(".project-workspace-header")).toHaveCSS("height", "56px");
    const bounds = (await selector.boundingBox())!;
    expect(bounds.width).toBeGreaterThan(204);
    expect(await selector.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
    const openUnity = page.getByRole("navigation", { name: "Project actions" }).getByRole("button", { name: "Open Unity", exact: true });
    expect(bounds.x + bounds.width).toBeLessThanOrEqual((await openUnity.boundingBox())!.x);
});

test("Project workspace Copy completes through Plan Apply and navigates to the copied Project", async ({ page }) => {
    await openHarness(page, "/projects/00000000-0000-4000-8000-000000000101");
    const main = page.getByRole("main");
    const projectActions = main.getByRole("navigation", { name: "Project actions" });
    await selectActionMenuItem(projectActions.getByRole("button", { name: /More actions for/ }), projectActions.getByRole("menuitem", { name: "Copy Project" }));
    const dialog = page.getByRole("dialog", { name: "Copy project" });
    const dialogHost = page.locator("md-dialog[open]");
    await expect(dialog).toBeVisible();
    await dialogHost.getByRole("button", { name: /Choose/ }).click();
    await page.getByRole("button", { name: "Review copy" }).click();
    await page.getByRole("button", { name: "Start copy" }).click();
    await expect(page.getByText("Task completed.", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Open project", exact: true }).click();
    await expect(page).toHaveURL(/\/projects\/00000000-0000-4000-8000-000000000061$/);
});

test("Project Copy opens the in-app form with the configured location and copy name as defaults", async ({ page }) => {
    await openHarness(page, "/projects/00000000-0000-4000-8000-000000000110");
    const projectActions = page.getByRole("main").getByRole("navigation", { name: "Project actions" });
    await selectActionMenuItem(projectActions.getByRole("button", { name: /More actions for/ }), projectActions.getByRole("menuitem", { name: "Copy Project" }));

    const dialog = page.getByRole("dialog", { name: "Copy project" });
    const dialogHost = page.locator("md-dialog[open]");
    await expect(dialog).toBeVisible();
    const nameField = dialogHost.locator("md-outlined-text-field").nth(0);
    const locationField = dialogHost.locator("md-outlined-text-field").nth(1);
    const choose = dialogHost.getByRole("button", { name: /Choose/ });
    const review = dialogHost.getByRole("button", { name: "Review copy" });
    await expect(nameField).toHaveJSProperty("value", "Sample Copy");
    await expect(locationField).toHaveJSProperty("value", "C:\\Fixture");
    await expect(review).toBeEnabled();
    const dialogBox = await dialog.boundingBox();
    expect(dialogBox).not.toBeNull();
    for (const element of [
        page.getByText(/Choose a name and location for the copied project/),
        nameField,
        locationField,
        choose,
        review
    ]) {
        const elementBox = await element.boundingBox();
        expect(elementBox).not.toBeNull();
        expect(elementBox!.x).toBeGreaterThanOrEqual(dialogBox!.x + 23);
        expect(elementBox!.x + elementBox!.width).toBeLessThanOrEqual(dialogBox!.x + dialogBox!.width - 23);
    }
});

test("Project Copy dialog contains long paths and actions without clipping", async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 720 });
    await openHarness(page, "/projects/00000000-0000-4000-8000-000000000110");
    const projectActions = page.getByRole("main").getByRole("navigation", { name: "Project actions" });
    await selectActionMenuItem(projectActions.getByRole("button", { name: /More actions for/ }), projectActions.getByRole("menuitem", { name: "Copy Project" }));

    const dialogHost = page.locator("md-dialog[open]");
    const nameField = dialogHost.locator("md-outlined-text-field").nth(0);
    await nameField.evaluate((element, value) => {
        const field = element as HTMLElement & { value: string };
        field.value = value;
        field.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: value, inputType: "insertText" }));
    }, "A-very-long-copy-name-that-forces-the-full-destination-path-to-wrap-within-the-dialog-boundary");
    await dialogHost.getByRole("button", { name: "Review copy" }).click();

    const dialog = page.getByRole("dialog", { name: "Copy project" });
    const action = dialogHost.getByRole("button", { name: "Start copy" });
    const dialogBox = await dialog.boundingBox();
    const actionBox = await action.boundingBox();
    expect(dialogBox).not.toBeNull();
    expect(actionBox).not.toBeNull();
    expect(actionBox!.x + actionBox!.width).toBeLessThanOrEqual(dialogBox!.x + dialogBox!.width);
    const contentWidth = await dialogHost.locator(".material-dialog-content").evaluate((element) => ({
        client: element.clientWidth,
        scroll: element.scrollWidth
    }));
    expect(contentWidth.scroll).toBeLessThanOrEqual(contentWidth.client);
});

test("Project directory deletion requires exact leaf confirmation and follows the durable Operation", async ({ page }) => {
    await openHarness(page, "/");
    const main = page.getByRole("main");
    const actions = main.locator(".project-row-actions");
    await selectActionMenuItem(actions.getByRole("button", { name: "More actions for <private-project>" }), actions.getByRole("menuitem", { name: "Remove Project" }));
    const removeDialog = page.getByRole("dialog", { name: "Remove this project?" });
    await page.getByRole("button", { name: "Delete Project Directory…" }).click();
    const dialog = page.getByRole("dialog", { name: "Permanently delete project directory?" });
    await expect(page.getByText(/does not use the Recycle Bin or Trash/)).toBeVisible();
    await expect(page.getByText(/No automatic backup will be created/)).toBeVisible();
    const apply = page.getByRole("button", { name: "Permanently delete" });
    await expect(apply).toBeDisabled();
    await page.getByRole("textbox", { name: "Confirm project directory name" }).fill("Sample");
    await expect(apply).toBeEnabled();
    await apply.click();
    await expect(dialog).not.toBeVisible();
    await expect(main.getByText("No registered projects")).toBeVisible();
    await expect(page.locator(".reminder-floating")).toBeHidden();
});

test("missing negotiated capabilities remain visibly unavailable without dispatching their actions", async ({ page }) => {
    await openHarness(page, "/projects", "capabilities-missing");
    await expect(page.getByRole("button", { name: "Create project" })).toBeDisabled();
    await page.getByRole("button", { name: "More project creation options" }).click();
    const register = page.locator(".alcomd-split-button md-menu-item").filter({ hasText: "Add existing project" });
    await expect(register).toHaveJSProperty("disabled", true);
    await expect(register).toHaveAttribute("title", /projects\.registry\.v1 was not negotiated/);
    await expect(page.locator(".alcomd-split-button md-menu-item").filter({ hasText: "Restore from backup" })).toHaveJSProperty("disabled", true);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("button", { name: "Open Unity" })).toBeDisabled();

    const actions = page.locator(".project-row-actions");
    await actions.getByRole("button", { name: "More actions for <private-project>" }).click();
    await expect(actions.locator("md-menu-item").filter({ hasText: "Copy Project" })).toHaveJSProperty("disabled", true);
    await expect(actions.locator("md-menu-item").filter({ hasText: "Remove Project" })).toHaveJSProperty("disabled", true);

    await openHarness(page, "/resources/user-packages", "capabilities-missing");
    await expect(page.getByRole("heading", { name: "Feature unavailable" })).toBeVisible();
    await expect(page.getByText(/packages\.user-packages\.v1 was not negotiated/)).toBeVisible();

    await openHarness(page, "/extensions/com.vrclearn.discord/ui/main", "capabilities-missing");
    await expect(page.getByRole("heading", { name: "Feature unavailable" })).toBeVisible();
    await expect(page.getByText(/extensions\.pages\.v1 was not negotiated/)).toBeVisible();
});

async function logProjectTableDiagnostics(page: Page, phase: string, original: unknown) {
    try {
        const samples = await page.evaluate(async (settle) => {
            const table = document.querySelector<HTMLTableElement>(".projects-list");
            if (table === null) return { missingTable: true };
            const inspect = (element: Element) => {
                const bounds = element.getBoundingClientRect();
                const style = getComputedStyle(element);
                return {
                    tag: element.tagName, class: element.className.slice(0, 100), text: element.textContent?.trim().slice(0, 32),
                    x: bounds.x, width: bounds.width, height: bounds.height, clientWidth: element.clientWidth, scrollWidth: element.scrollWidth,
                    minWidth: style.minWidth, maxWidth: style.maxWidth, tableLayout: style.tableLayout,
                    fontFamily: style.fontFamily.slice(0, 160), fontSize: style.fontSize, lineHeight: style.lineHeight
                };
            };
            const viewport = document.querySelector(".desktop-list-viewport");
            const actions = table.querySelector(".project-row-actions");
            const snapshot = () => ({
                atMs: performance.now(), viewport: { width: innerWidth, height: innerHeight, scale: devicePixelRatio }, fonts: document.fonts.status,
                main: inspect(document.getElementById("main-content")!), table: inspect(table), scrollViewport: viewport === null ? null : inspect(viewport),
                columns: Array.from(table.querySelectorAll("thead th")).slice(0, 8).map(inspect),
                firstCells: Array.from(table.querySelectorAll("tbody tr:first-child td")).slice(0, 8).map((cell) => ({ width: cell.getBoundingClientRect().width, clientWidth: cell.clientWidth, scrollWidth: cell.scrollWidth })),
                actions: actions === null ? null : { ...inspect(actions), children: Array.from(actions.children).slice(0, 8).map(inspect) }
            });
            const before = snapshot();
            if (!settle) return { before };
            const controls = Array.from(table.querySelectorAll<HTMLElement & { updateComplete?: Promise<unknown> }>("md-filled-button, md-filled-tonal-button, md-text-button, md-icon-button")).slice(0, 16);
            let timer = 0;
            const completion = Promise.all([document.fonts.ready, ...controls.map((element) => element.updateComplete)]).then(async () => {
                await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
                await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
                return "complete";
            });
            const wait = await Promise.race([completion, new Promise<string>((resolve) => { timer = window.setTimeout(() => resolve("diagnostic_budget_exhausted"), 300); })]);
            clearTimeout(timer);
            return { before, wait, after: snapshot() };
        }, phase === "after-resize");
        const platformFonts = [];
        if (phase === "after-resize") {
            const session = await page.context().newCDPSession(page);
            try {
                await session.send("DOM.enable");
                await session.send("CSS.enable");
                const { root } = await session.send("DOM.getDocument");
                for (const selector of [".projects-list thead th:first-child .desktop-list-sort-label", ".projects-list tbody tr:first-child td:first-child strong"]) {
                    const { nodeId } = await session.send("DOM.querySelector", { nodeId: root.nodeId, selector });
                    if (nodeId !== 0) {
                        const { fonts } = await session.send("CSS.getPlatformFontsForNode", { nodeId });
                        platformFonts.push({ selector, fonts: fonts.slice(0, 6).map((font) => ({ familyName: font.familyName.slice(0, 120), postScriptName: font.postScriptName.slice(0, 120), isCustomFont: font.isCustomFont, glyphCount: font.glyphCount })) });
                    }
                }
            } finally {
                await session.detach();
            }
        }
        console.log("M7_PROJECT_TABLE_GEOMETRY " + JSON.stringify({ phase, original, samples, platformFonts }));
    } catch (error) {
        console.log("M7_PROJECT_TABLE_GEOMETRY " + JSON.stringify({ phase, original, diagnosticError: String(error).slice(0, 240) }));
    }
}

async function openHarness(page: Page, route: string, state = "ready") {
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

test("shared buttons use MD3 spacing by variant and preserve changing-label width", async ({ page }) => {
    await page.goto("/browser-harness.html?material=1");
    await page.evaluate(() => document.fonts.ready);
    for (const prefix of ["width-", "icon-width-"]) {
        const widths = [];
        for (const variant of ["filled", "tonal", "outlined"]) {
            const button = page.getByTestId(prefix + variant);
            await expect(button).toHaveCSS("padding-inline-start", prefix === "width-" ? "24px" : "16px");
            await expect(button).toHaveCSS("padding-inline-end", "24px");
            widths.push((await button.boundingBox())!.width);
        }
        expect(Math.max(...widths) - Math.min(...widths)).toBeLessThan(0.5);
        const text = page.getByTestId(prefix + "text");
        await expect(text).toHaveCSS("padding-inline-start", "12px");
        await expect(text).toHaveCSS("padding-inline-end", prefix === "width-" ? "12px" : "16px");
        expect(widths[0]! - (await text.boundingBox())!.width).toBeCloseTo(prefix === "width-" ? 24 : 12, 1);
    }
    const changing = page.getByTestId("changing-label");
    const neighbor = page.getByTestId("stable-neighbor");
    const initial = await changing.boundingBox();
    const neighborInitial = await neighbor.boundingBox();
    await expect(changing.getByRole("button")).toHaveAccessibleName("Refresh");
    await expect(changing.locator(':scope > md-icon[slot="icon"]')).toHaveCount(1);
    for (const label of ["Refreshing…", "Refresh", "Refreshing…"]) {
        await changing.click();
        await expect(changing.getByRole("button")).toHaveAccessibleName(label);
        expect((await changing.boundingBox())!.width).toBe(initial!.width);
        expect((await neighbor.boundingBox())!.x).toBe(neighborInitial!.x);
    }
});

test("resource navigation keeps each button width when selection changes", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fresources%2Frepositories&state=ready");
    await expect(page.getByRole("table", { name: "Repositories", exact: true })).toBeVisible();
    const nav = page.locator(".resource-navigation");
    await expect(nav.locator("md-outlined-segmented-button")).toHaveCount(3);
    await expect(nav.getByRole("button", { name: "Repositories", exact: true })).toHaveAttribute("aria-pressed", "true");
    const before = await nav.locator("md-outlined-segmented-button").evaluateAll(elements => elements.map(element => ({ label: element.getAttribute("label"), width: element.getBoundingClientRect().width })));
    await nav.getByRole("button", { name: "Templates", exact: true }).click();
    await expect(page).toHaveURL(/\/resources\/templates$/);
    await expect(page.getByRole("table", { name: "Templates", exact: true })).toBeVisible();
    await expect(nav.getByRole("button", { name: "Templates", exact: true })).toHaveAttribute("aria-pressed", "true");
    const after = await nav.locator("md-outlined-segmented-button").evaluateAll(elements => elements.map(element => ({ label: element.getAttribute("label"), width: element.getBoundingClientRect().width })));
    expect(after).toEqual(before);
});

test("segmented controls support keyboard selection, disabled items and rejected navigation", async ({ page }) => {
    await page.goto("/browser-harness.html?material=1");
    await expect(page.getByRole("group", { name: "Selection evidence" })).toBeVisible();
    const group = page.locator("md-outlined-segmented-button-set").filter({ has: page.getByRole("button", { name: "First section" }) });
    const first = group.getByRole("button", { name: "First section" });
    const last = group.getByRole("button", { name: "Last section" });
    const disabled = group.getByRole("button", { name: "Unavailable section" });
    await expect(first).toHaveAttribute("aria-pressed", "true");
    await expect(disabled).toBeDisabled();
    await first.click();
    await expect(page.getByTestId("selection-count")).toHaveText("0");
    await page.keyboard.press("Tab");
    await expect(last).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(last).toHaveAttribute("aria-pressed", "true");
    await expect(first).toHaveAttribute("aria-pressed", "false");
    await expect(page.getByTestId("selection-count")).toHaveText("1");
    await page.keyboard.press("Shift+Tab");
    await expect(first).toBeFocused();
    await page.keyboard.press("Space");
    await expect(first).toHaveAttribute("aria-pressed", "true");
    await group.getByRole("button", { name: "Guarded section" }).click();
    await expect(first).toHaveAttribute("aria-pressed", "true");
    await expect(group.getByRole("button", { name: "Guarded section" })).toHaveAttribute("aria-pressed", "false");
    await expect(page.getByTestId("selection-count")).toHaveText("3");
});
