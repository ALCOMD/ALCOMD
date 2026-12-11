import { selectSettingsSection } from "./settings-sections";
import { expect, test, type Locator } from "@playwright/test";
import { chromiumLaunchOptions } from "./chromium-launch-options";

test.use({
    viewport: { width: 1440, height: 900 },
    // Headless Chromium otherwise hides the actual hit area we must drag.
    launchOptions: { ...chromiumLaunchOptions, ignoreDefaultArgs: ["--hide-scrollbars"] }
});

async function expectScrollbarTheme(scroller: Locator) {
    await expect(scroller).toHaveAttribute("data-overlayscrollbars-viewport", /scrollbarHidden/);
    await expect(scroller.locator(":scope > .os-scrollbar")).toHaveCount(2);
    await expect(scroller.locator(":scope > .os-scrollbar .os-scrollbar-handle")).toHaveCount(2);
    const vertical = scroller.locator(":scope > .os-scrollbar-vertical");
    await expect(vertical).toHaveCSS("width", "10px");
    await expect(vertical.locator(".os-scrollbar-handle")).toHaveCSS("border-radius", "999px");
    expect(await scroller.evaluate((element) => getComputedStyle(element).scrollbarWidth === "none"
        || getComputedStyle(element, "::-webkit-scrollbar").display === "none")).toBe(true);
    const colors = await vertical.evaluate((element) => {
        const probe = document.createElement("span");
        probe.style.color = getComputedStyle(element).getPropertyValue("--md-sys-color-outline");
        document.body.append(probe);
        const colors = { actual: getComputedStyle(element.querySelector(".os-scrollbar-handle")!).backgroundColor, expected: getComputedStyle(probe).color };
        probe.remove();
        return colors;
    });
    expect(colors.actual).toBe(colors.expected);
}

test("all shared lists and page scrollers use the application scrollbar theme", async ({ page }) => {
    const routes = [
        ["/projects", "ready"],
        ["/projects/00000000-0000-4000-8000-000000000101/packages", "package-multiple"],
        ["/resources/repositories", "ready"],
        ["/resources/repositories/00000000-0000-4000-8000-000000000102", "ready"],
        ["/resources/user-packages", "package-user-source"],
        ["/resources/templates", "ready"],
        ["/settings", "ready"],
        ["/operations", "ready"],
    ];
    for (const [route, state] of routes) {
        await page.goto(`/browser-harness.html?route=${encodeURIComponent(route!)}&state=${state}`);
        if (route === "/settings") await selectSettingsSection(page, "associations");
        const list = page.locator(".desktop-list-viewport").first();
        await expect(list.locator("tbody tr").first()).toBeVisible();
        await page.mouse.move(1439, 899);
        await expectScrollbarTheme(list);
        await expectScrollbarTheme(page.locator(".primary-navigation"));
    }
    await page.locator("html").evaluate((element) => { element.dataset.appearance = "dark"; });
    await expectScrollbarTheme(page.locator(".desktop-list-viewport").first());
});

test("first-run setup centers a bounded workspace and keeps the sidebar, title and footer in place across steps", async ({ page }) => {
    const layoutBounds = () => page.locator(".app-body").evaluate((element) => {
        const frame = element.getBoundingClientRect();
        const navigation = element.querySelector(".primary-navigation")!;
        const sidebar = navigation.getBoundingClientRect();
        const firstItem = navigation.querySelector("nav .navigation-item, .onboarding-steps > li")!.getBoundingClientRect();
        const main = element.querySelector(".main-content")!.getBoundingClientRect();
        return {
            railWidth: sidebar.width,
            firstItemInset: firstItem.y - sidebar.y,
            firstItemHeight: firstItem.height,
            mainStart: main.x - frame.x,
            mainInset: frame.right - main.right,
        };
    });
    await page.setViewportSize({ width: 1400, height: 760 });
    await page.goto("/browser-harness.html?route=%2Fprojects&state=ready");
    await expect(page.getByRole("heading", { name: "Projects", exact: true })).toBeVisible();
    const wideBounds = await layoutBounds();
    await page.setViewportSize({ width: 900, height: 760 });
    const railBounds = await layoutBounds();
    await page.goto("/browser-harness.html?onboarding-fixture=disabled");
    const viewport = page.getByRole("main");
    await expect(viewport.getByRole("heading", { name: "Appearance", exact: true })).toBeVisible();
    const body = viewport.locator(".onboarding-body");
    const workspace = page.locator(".onboarding-workspace");
    for (const [width, expected] of [[900, railBounds], [1400, wideBounds]] as const) {
        await page.setViewportSize({ width, height: 760 });
        expect(await layoutBounds()).toEqual(expected);
        const appearance = (await viewport.getByRole("region", { name: "Appearance", exact: true }).boundingBox())!;
        const theme = (await viewport.getByRole("region", { name: "Theme", exact: true }).boundingBox())!;
        expect(theme.x).toBe(appearance.x);
        expect(theme.width).toBe(appearance.width);
        expect(theme.y).toBeGreaterThanOrEqual(appearance.y + appearance.height);
        const { x, y, width: frameWidth, height: frameHeight } = (await workspace.boundingBox())!;
        expect(x).toBeGreaterThan(0);
        expect(y).toBeGreaterThan(0);
        expect(frameWidth).toBeLessThanOrEqual(1008);
        expect(frameHeight).toBeLessThanOrEqual(640);
        expect(Math.abs(width - frameWidth - 2 * x)).toBeLessThanOrEqual(1);
        expect(Math.abs(760 - frameHeight - 2 * y)).toBeLessThanOrEqual(1);
    }
    await expectScrollbarTheme(body);
    await expect.poll(() => viewport.evaluate((element) => element.scrollHeight - element.clientHeight)).toBe(0);

    const chromeBounds = () => page.locator(".app-body").evaluate((element) => [".onboarding-sidebar", "header", "footer"].map((selector) => {
        const { x, y, width, height } = element.querySelector(selector)!.getBoundingClientRect();
        return { x, y, width, height };
    }));
    const welcome = await chromeBounds();
    const next = viewport.getByRole("button", { name: "Next", exact: true });
    await next.click();
    await expect(viewport.getByRole("heading", { name: "What will you use ALCOMD for?" })).toBeFocused();
    await expectScrollbarTheme(body);
    await expect(body.locator(":scope > .os-scrollbar-visible")).toHaveCount(0);
    expect(await chromeBounds()).toEqual(welcome);
    await viewport.getByRole("radio", { name: "VRChat projects" }).click();
    expect(await chromeBounds()).toEqual(welcome);
    await next.click();
    await expect(viewport.getByRole("heading", { name: "Import existing data", exact: true })).toBeFocused();
    expect(await chromeBounds()).toEqual(welcome);
});

test("first-run setup uses the shared scrollbar and responds to wheel and keyboard input after resizing", async ({ page }) => {
    await page.setViewportSize({ width: 900, height: 760 });
    await page.goto("/browser-harness.html?onboarding-fixture=fresh");
    const viewport = page.getByRole("main");
    const welcome = viewport.getByRole("heading", { name: "Welcome to ALCOMD" });
    await expect(welcome).toBeFocused();
    await page.setViewportSize({ width: 560, height: 480 });
    const progress = page.getByRole("list", { name: "Setup progress" });
    const layout = (await progress.boundingBox())!;
    const card = (await viewport.boundingBox())!;
    expect(layout.y + layout.height).toBeLessThanOrEqual(card.y);
    const body = viewport.locator(".onboarding-body");
    const footer = (await viewport.locator("footer").boundingBox())!;
    await expectScrollbarTheme(body);
    await expect(body.locator(":scope > .os-scrollbar-vertical")).toHaveClass(/os-scrollbar-visible/);

    await page.keyboard.press("Tab");
    await expect(body).toBeFocused();
    await body.hover({ position: { x: 8, y: 80 } });
    await page.mouse.wheel(0, 220);
    await expect.poll(() => body.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
    await page.keyboard.press("End");
    await expect(viewport.getByRole("combobox", { name: "Color scheme", exact: true })).toBeInViewport({ ratio: 0.95 });
    expect(await viewport.locator("footer").boundingBox()).toEqual(footer);
    await page.keyboard.press("Home");
    await expect.poll(() => body.evaluate((element) => element.scrollTop)).toBe(0);
    await viewport.getByRole("button", { name: "Next", exact: true }).click();
    await expect(viewport.getByRole("heading", { name: "What will you use ALCOMD for?" })).toBeFocused();
    await expect(body.locator(":scope > .os-scrollbar")).toHaveCount(2);
    await page.setViewportSize({ width: 320, height: 440 });
    const choices = viewport.locator(".onboarding-purpose .material-toggle");
    const general = (await choices.nth(0).boundingBox())!;
    const vrchat = (await choices.nth(1).boundingBox())!;
    expect(vrchat.y).toBeGreaterThanOrEqual(general.y + general.height);
    await expect.poll(() => body.evaluate((element) => element.scrollWidth - element.clientWidth)).toBe(0);
});

test("painted scrollbars retain wheel, horizontal scrolling and thumb dragging", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fprojects&state=ready");
    const viewport = page.locator(".desktop-list-viewport");
    await expect(viewport.locator("tbody tr").first()).toBeVisible();
    await viewport.evaluate((element) => {
        const body = element.querySelector("tbody")!;
        const row = body.firstElementChild!;
        for (let index = 0; index < 60; index++) body.append(row.cloneNode(true));
        element.querySelector("table")!.style.minWidth = "1800px";
    });
    const vertical = viewport.locator(":scope > .os-scrollbar-vertical");
    const horizontal = viewport.locator(":scope > .os-scrollbar-horizontal");
    await page.mouse.move(1439, 899);
    await expect(vertical).toHaveCSS("opacity", "0");
    const box = (await viewport.boundingBox())!;
    // Sample during movement: an eventual hidden assertion would miss a transient reveal.
    const movementOpacity: string[][] = [];
    for (let index = 0; index < 6; index++) {
        await page.mouse.move(box.x + box.width / 2 + index * 10, box.y + 100 + index * 5, { steps: 4 });
        movementOpacity.push(await viewport.evaluate(async (element) => {
            await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
            return Array.from(element.querySelectorAll(":scope > .os-scrollbar"), (bar) => getComputedStyle(bar).opacity);
        }));
    }
    expect(movementOpacity).toEqual(Array.from({ length: 6 }, () => ["0", "0"]));
    // Both hidden tracks must be discoverable without scrolling or clicking.
    for (const bar of [vertical, horizontal]) {
        const track = (await bar.locator(".os-scrollbar-track").boundingBox())!;
        await page.mouse.move(track.x + track.width / 2, track.y + track.height / 2);
        await expect(bar).toHaveCSS("opacity", "1");
        expect(await viewport.evaluate((element) => [element.scrollLeft, element.scrollTop])).toEqual([0, 0]);
        await page.mouse.move(box.x + box.width / 2, box.y + 100);
        await expect(bar).toHaveCSS("opacity", "0");
    }
    await page.mouse.move(1439, 899);
    await expect(vertical).toHaveCSS("opacity", "0");
    await expect(horizontal).toHaveCSS("opacity", "0");
    // A scroll also reveals the controls when the pointer is outside the viewport.
    await viewport.evaluate((element) => { element.scrollTop = 50; });
    await expect(vertical).toHaveCSS("opacity", "1");
    await expect(vertical).toHaveCSS("opacity", "0");
    expect(await viewport.evaluate((element) => {
        if (!(element instanceof HTMLElement)) throw new Error("Expected an HTML scroll viewport");
        return { x: element.offsetHeight - element.clientHeight, y: element.offsetWidth - element.clientWidth };
    })).toEqual({ x: 0, y: 0 });
    await page.mouse.move(box.x + box.width / 2, box.y + 100);
    await page.mouse.wheel(0, 400);
    await expect.poll(() => viewport.evaluate((element) => element.scrollTop)).toBeGreaterThan(200);
    await page.mouse.wheel(350, 0);
    await expect.poll(() => viewport.evaluate((element) => element.scrollLeft)).toBeGreaterThan(100);
    await viewport.evaluate((element) => { element.scrollTop = 0; element.scrollLeft = 0; });
    const handle = vertical.locator(".os-scrollbar-handle");
    await expect(handle).toHaveCSS("pointer-events", "auto");
    await handle.hover();
    // The idle timer may expire, but hovering the scrollbar itself keeps it visible.
    await expect(vertical).toHaveClass(/os-scrollbar-auto-hide-hidden/);
    await expect(vertical).toHaveCSS("opacity", "1");
    await page.mouse.move(box.x + box.width / 2, box.y + 100);
    await expect(vertical).toHaveCSS("opacity", "0");
    await viewport.evaluate((element) => { element.scrollTop = 1; });
    await expect(vertical).toHaveCSS("opacity", "1");
    await handle.hover();
    const thumbBox = (await handle.boundingBox())!;
    await page.mouse.move(thumbBox.x + thumbBox.width / 2, thumbBox.y + thumbBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(thumbBox.x + thumbBox.width / 2, thumbBox.y + 180, { steps: 12 });
    await page.mouse.move(box.x + box.width / 2, thumbBox.y + 180);
    await expect(vertical).toHaveClass(/os-scrollbar-auto-hide-hidden/);
    await expect(vertical).toHaveCSS("opacity", "1");
    await page.mouse.up();
    await expect.poll(() => viewport.evaluate((element) => element.scrollTop)).toBeGreaterThan(300);
    await page.mouse.move(1439, 899);
    await page.screenshot({ path: test.info().outputPath("custom-scrollbars.png") });
    await viewport.locator("tbody").evaluate((element) => {
        while (element.children.length > 1) element.lastElementChild!.remove();
    });
    await expect(vertical).toHaveCSS("opacity", "0");
    const detached = await viewport.elementHandle();
    await page.locator("#primary-navigation .navigation-item").filter({ hasText: "Resources" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Resources", exact: true })).toBeVisible();
    expect(await detached!.evaluate((element) => ({
        connected: element.isConnected,
        bars: element.querySelectorAll(".os-scrollbar").length,
        initialized: element.hasAttribute("data-overlayscrollbars-viewport")
    }))).toEqual({ connected: false, bars: 0, initialized: false });
});

test("Material dialog and select use real handles while native text editing stays intact", async ({ page }) => {
    await page.goto("/browser-harness.html?material=1");
    await page.getByRole("button", { name: "Open dialog", exact: true }).click();
    const host = page.locator("md-dialog[open]");
    const content = host.locator(".material-dialog-content");
    await content.evaluate((element) => {
        for (let index = 0; index < 40; index++) {
            const paragraph = document.createElement("p");
            paragraph.textContent = `Scrollable dialog evidence ${index}`;
            element.append(paragraph);
        }
    });
    const scroller = host.locator(".scroller");
    await expect.poll(() => scroller.evaluate((element) => element.scrollHeight > element.clientHeight)).toBe(true);
    await page.mouse.move(1439, 899);
    await expectScrollbarTheme(scroller);
    await expect(host.locator("style[data-alcomd-scrollbars]")).toHaveCount(1);
    await scroller.hover();
    await page.mouse.wheel(0, 320);
    await expect.poll(() => scroller.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
    await page.keyboard.press("Escape");
    await expect(host).toHaveCount(0);
    const select = page.locator("md-filled-select");
    await select.evaluate((element) => {
        const option = element.querySelector("md-select-option")!;
        for (let index = 0; index < 24; index++) {
            const clone = option.cloneNode(true) as HTMLElement;
            clone.setAttribute("value", `scroll-option-${index}`);
            clone.removeAttribute("selected");
            element.append(clone);
        }
    });
    await page.getByRole("combobox", { name: "Project type" }).click();
    const menu = select.locator("md-menu .items");
    await expect(menu).toBeVisible();
    await page.mouse.move(1439, 899);
    await expectScrollbarTheme(menu);
    const menuClosed = await select.evaluateHandle((element) => ({
        event: new Promise<void>((resolve) => element.addEventListener("closed", () => resolve(), { once: true }))
    }));
    await page.keyboard.press("Escape");
    await menuClosed.evaluate((value) => value.event);
    await menuClosed.dispose();
    await page.locator("md-outlined-text-field").evaluate((element) => {
        (element as HTMLElement & { type: string; value: string }).type = "textarea";
        (element as HTMLElement & { value: string }).value = "Multiline content\n".repeat(30);
    });
    const textarea = page.locator("md-outlined-text-field textarea");
    await expect(textarea).toBeVisible();
    await textarea.focus();
    await page.keyboard.press("Control+End");
    await expect.poll(() => textarea.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
    await expect(page.locator("md-outlined-text-field style[data-alcomd-scrollbars]")).toHaveCount(0);
    await expect(select.locator("md-menu style[data-alcomd-scrollbars]")).toHaveCount(1);
    await page.emulateMedia({ forcedColors: "active" });
    await page.getByRole("combobox", { name: "Project type" }).click();
    await expect(menu.locator(":scope > .os-scrollbar-vertical .os-scrollbar-handle")).toHaveCSS("background-color", "rgb(0, 0, 0)");
});
