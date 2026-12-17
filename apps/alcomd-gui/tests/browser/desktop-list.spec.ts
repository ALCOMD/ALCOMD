import { expect, test } from "@playwright/test";

test("DesktopList keeps scrolling internal by default and lets page rows scroll with the document", async ({ page }) => {
    await page.goto("/tests/browser/desktop-list.html");
    const internal = page.locator(".desktop-list-viewport").filter({ has: page.getByRole("table", { name: "Internal" }) });
    const external = page.locator(".desktop-list-viewport").filter({ has: page.getByRole("table", { name: "Page" }) });
    await expect(internal).toHaveClass(/alcomd-scroll-area/);
    await expect(external).toBeVisible();
    await expect(external).not.toHaveClass(/alcomd-scroll-area/);
    await expect(external.locator(".os-scrollbar")).toHaveCount(0);
    expect(await external.evaluate(el => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(1);

    await internal.evaluate(el => el.scrollTop = 100);
    expect(await internal.evaluate(el => el.scrollTop)).toBe(100);
    expect(await page.evaluate(() => window.scrollY)).toBe(0);

    await page.evaluate(() => window.scrollTo(0, 400));
    await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(400);
    expect(await external.evaluate(el => el.scrollTop)).toBe(0);
    expect((await external.locator("thead").boundingBox())!.y).toBeCloseTo(0, 1);
    await external.getByText("Item 59", { exact: true }).scrollIntoViewIfNeeded();
    await expect(external.getByText("Item 59", { exact: true })).toBeInViewport();
});
