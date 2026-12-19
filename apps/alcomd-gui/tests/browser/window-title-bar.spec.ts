import { expect, test } from "@playwright/test";

test("the custom title bar fits the minimum window and operates the current window", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 480 });
    await page.goto("/browser-harness.html?window-title-bar=custom");

    const titleBar = page.locator(".window-title-bar");
    await expect(titleBar.locator("[data-tauri-drag-region]")).toHaveText("ALCOMD3E");
    const controls = titleBar.getByRole("group", { name: "Window controls" });
    await expect(controls.locator("[data-tauri-drag-region]")).toHaveCount(0);
    const icons = controls.locator('svg.window-caption-icon[aria-hidden="true"]');
    await expect(icons).toHaveCount(3);
    expect(await icons.evaluateAll((items) => items.map((icon) => {
        const { width, height } = icon.getBoundingClientRect();
        return [width, height];
    }))).toEqual([[16, 16], [16, 16], [16, 16]]);
    await expect(page.locator(".app-body")).toBeVisible();
    const titleBarBounds = await titleBar.boundingBox();
    const bodyBounds = await page.locator(".app-body").boundingBox();
    expect(bodyBounds?.y).toBe(titleBarBounds?.height);
    expect((bodyBounds?.y ?? 0) + (bodyBounds?.height ?? 0)).toBe(480);

    const captionButtons = controls.locator(".window-title-bar-button");
    const captionBounds = await captionButtons.evaluateAll((items) => items.map((item) => {
        const { top, bottom, left, right } = item.getBoundingClientRect();
        return { top, bottom, left, right };
    }));
    expect(captionBounds.map(({ top, bottom }) => [top, bottom])).toEqual([[0, 40], [0, 40], [0, 40]]);
    expect(captionBounds.map(({ left, right }) => right - left)).toEqual([40, 40, 40]);
    expect(captionBounds[0]?.right).toBe(captionBounds[1]?.left);
    expect(captionBounds[1]?.right).toBe(captionBounds[2]?.left);
    expect(captionBounds[2]?.right).toBe(320);

    const minimize = controls.getByRole("button", { name: "Minimize window" });
    await minimize.hover();
    const ripple = captionButtons.first().locator("md-ripple");
    await expect(ripple).toHaveCSS("border-radius", "0px");
    const rippleSurface = ripple.locator(".surface");
    await expect(rippleSurface).toHaveClass(/\bhovered\b/);
    await page.mouse.down();
    await expect(rippleSurface).toHaveClass(/\bpressed\b/);
    await page.mouse.up();

    const maximize = controls.getByRole("button", { name: "Maximize window" });
    await maximize.focus();
    await maximize.press("Enter");
    await controls.getByRole("button", { name: "Restore window" }).click();
    await expect(maximize).toBeVisible();

    await page.evaluate(() => window.dispatchEvent(new Event("fixture-window-fullscreen")));
    await expect(titleBar).toHaveCount(0);
    await page.evaluate(() => window.dispatchEvent(new Event("fixture-window-fullscreen")));
    await expect(titleBar).toBeVisible();

    const close = controls.getByRole("button", { name: "Close window" });
    await close.hover();
    const closeRipple = captionButtons.last().locator("md-ripple");
    await expect(closeRipple.locator(".surface")).toHaveClass(/\bhovered\b/);
    const themeError = await titleBar.evaluate((element) => getComputedStyle(element).getPropertyValue("--md-sys-color-error").trim());
    await expect(closeRipple).toHaveCSS("--md-ripple-hover-color", themeError);
    await expect(captionButtons.last()).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    const hoverIconColor = await close.evaluate((element) => getComputedStyle(element).color);
    await page.mouse.down();
    await expect(closeRipple.locator(".surface")).toHaveClass(/\bpressed\b/);
    await expect(closeRipple).toHaveCSS("--md-ripple-pressed-color", themeError);
    await expect(close).toHaveCSS("color", hoverIconColor);
    await page.mouse.up();
    await expect(close).toHaveCSS("color", hoverIconColor);
    expect(await page.evaluate(() => window.resourceRequests.map(({ method }) => method))).toEqual(expect.arrayContaining([
        "plugin:window|minimize",
        "plugin:window|close",
    ]));
});

test("double-clicking the drag region uses the same maximize and restore action", async ({ page }) => {
    await page.goto("/browser-harness.html?window-title-bar=custom");
    const dragRegion = page.locator("[data-tauri-drag-region]");
    await dragRegion.dblclick();
    await expect(page.getByRole("button", { name: "Restore window" })).toBeVisible();
    await dragRegion.dblclick();
    await expect(page.getByRole("button", { name: "Maximize window" })).toBeVisible();
});

test("a shared modal leaves the title bar interactive and blocks the page behind it", async ({ page }) => {
    await page.setViewportSize({ width: 380, height: 480 });
    await page.goto("/browser-harness.html?route=/resources/repositories&window-title-bar=custom");

    const add = page.getByRole("button", { name: "Add repository", exact: true });
    const lifecycle = await page.evaluateHandle(() => ({
        opened: new Promise<void>((resolve) => {
            const onOpened = (event: Event) => {
                if (!(event.target instanceof HTMLElement) || !event.target.matches("md-dialog")) return;
                document.removeEventListener("opened", onOpened, true);
                resolve();
            };
            document.addEventListener("opened", onOpened, true);
        })
    }));
    try {
        await add.click();
        await lifecycle.evaluate((events) => events.opened);
    } finally {
        await lifecycle.dispose();
    }
    const dialog = page.getByRole("dialog", { name: "Add repository", exact: true });
    await expect(dialog).toBeVisible();
    const titleBar = page.locator(".window-title-bar");
    await expect(page.locator("md-dialog[open] .window-title-bar")).toBeVisible();
    expect((await titleBar.boundingBox())?.y).toBe(0);
    expect((await dialog.boundingBox())?.y).toBeGreaterThanOrEqual(40);

    // A real pointer event must hit the top-layer drag region, rather than the backdrop.
    const dragRegion = titleBar.locator("[data-tauri-drag-region]");
    await dragRegion.dblclick();
    await expect(titleBar.getByRole("button", { name: "Restore window" })).toBeVisible();
    await expect(dialog).toBeVisible();
    await expect(add.click({ trial: true, timeout: 500 })).rejects.toThrow();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(page.locator(".app-shell > .window-title-bar-space > .window-title-bar")).toBeVisible();
});

test("the browser harness has no desktop window controls", async ({ page }) => {
    await page.goto("/browser-harness.html");
    await expect(page.locator(".app-body")).toBeVisible();
    await expect(page.locator(".window-title-bar")).toHaveCount(0);
    expect((await page.locator(".app-body").boundingBox())?.y).toBe(0);
});
