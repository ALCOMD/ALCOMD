import { expect, test } from "@playwright/test";

const projectId = "00000000-0000-4000-8000-000000000101";

for (const route of ["/projects", "/projects/" + projectId + "/packages"]) {
    test("desktop window events change the Unity action in " + route, async ({ page }) => {
        await page.goto("/browser-harness.html?route=" + encodeURIComponent(route) + "&state=unity-automatic&unityWindows=1");
        const controls = route === "/projects" ? page.locator(".project-row-actions").first() : page.getByRole("navigation", { name: "Project actions" });
        const launchButton = controls.locator(route === "/projects" ? ".project-open-unity-action" : ".alcomd-split-button-primary");
        const alignment = () => launchButton.evaluate((button) => {
            const icon = button.querySelector('[slot="icon"]')!.getBoundingClientRect();
            const label = document.createRange();
            label.selectNodeContents(button.querySelector(".alcomd-button-label > span:last-child")!);
            const text = label.getBoundingClientRect();
            return { iconLeft: icon.left, textCenter: text.left + text.width / 2, gap: text.left - icon.right };
        });
        const open = controls.getByRole("button", { name: "Open Unity", exact: true });
        await expect(open).toBeEnabled();
        const openAlignment = await alignment();
        expect(openAlignment.gap).toBeGreaterThan(8);
        await expect.poll(() => page.evaluate(() => window.unityWindowEvidence?.reads)).toBe(1);
        const width = (await open.boundingBox())?.width;
        await page.clock.install();
        await page.clock.fastForward(20_000);
        expect(await page.evaluate(() => ({ reads: window.unityWindowEvidence?.reads, starts: window.unityWindowEvidence?.starts }))).toEqual({ reads: 1, starts: 1 });

        await page.evaluate((id) => window.unityWindowEvidence!.set(id, "opening"), projectId);
        const opening = controls.getByRole("button", { name: "Opening…", exact: true });
        await expect(opening).toBeDisabled();
        const openingAlignment = await alignment();
        expect(openingAlignment.iconLeft).toBeCloseTo(openAlignment.iconLeft, 1);
        expect(openingAlignment.textCenter).toBeCloseTo(openAlignment.textCenter, 1);
        expect(openingAlignment.gap).toBeGreaterThan(8);
        expect((await opening.boundingBox())?.width).toBe(width);

        await page.evaluate((id) => window.unityWindowEvidence!.set(id, "ready"), projectId);
        const front = controls.getByRole("button", { name: "Bring to front", exact: true });
        await expect(front).toBeEnabled();
        const frontAlignment = await alignment();
        expect(frontAlignment.iconLeft).toBeCloseTo(openAlignment.iconLeft, 1);
        expect(frontAlignment.textCenter).toBeCloseTo(openAlignment.textCenter, 1);
        expect(frontAlignment.gap).toBeCloseTo(8, 1);
        expect((await front.boundingBox())?.width).toBe(width);
        await page.evaluate(() => {
            const windows = window.unityWindowEvidence!;
            const focus = windows.focus.bind(windows);
            windows.focus = async (id, revision) => {
                const completion = new Promise<void>((resolve) => {
                    window.addEventListener("test-unity-focus-complete", () => resolve(), { once: true });
                });
                await focus(id, revision);
                await completion;
            };
        });
        await front.click();
        await expect.poll(() => page.evaluate(() => window.unityWindowEvidence?.focused)).toEqual([{ projectId, revision: 2 }]);
        await expect(front).toBeEnabled();
        await front.click();
        expect(await page.evaluate(() => window.unityWindowEvidence?.focused)).toEqual([{ projectId, revision: 2 }]);
        await page.evaluate(() => { window.dispatchEvent(new Event("test-unity-focus-complete")); });
        await front.click();
        await expect.poll(() => page.evaluate(() => window.unityWindowEvidence?.focused.length)).toBe(2);
        await page.evaluate(() => { window.dispatchEvent(new Event("test-unity-focus-complete")); });
        expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch"))).toEqual([]);
        await page.evaluate((id) => window.unityWindowEvidence!.set(id, "closed"), projectId);
        await expect(open).toBeEnabled();
    });
}

test("failed foreground activation reports the error without launching Unity", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&state=unity-automatic&unityWindows=1&unityFocusDenied=1");
    await expect.poll(() => page.evaluate(() => window.unityWindowEvidence?.reads)).toBe(1);
    await page.evaluate((id) => window.unityWindowEvidence!.set(id, "ready"), projectId);
    await page.getByRole("button", { name: "Bring to front", exact: true }).first().click();
    await expect(page.getByRole("region", { name: "Notifications" })).toContainText("Bring to front");
    expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch"))).toEqual([]);
});

test("a vanished Unity window leaves no dialog or notification and allows a retry", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&state=unity-automatic&unityWindows=1&unityWindowDisappears=1");
    const controls = page.locator(".project-row-actions").first();
    await expect.poll(() => page.evaluate(() => window.unityWindowEvidence?.reads)).toBe(1);
    await page.evaluate((id) => window.unityWindowEvidence!.set(id, "ready"), projectId);
    const front = controls.getByRole("button", { name: "Bring to front", exact: true });
    await front.click();
    await expect.poll(() => page.evaluate(() => window.unityWindowEvidence?.focused.length)).toBe(1);
    await front.click();
    await expect.poll(() => page.evaluate(() => window.unityWindowEvidence?.focused.length)).toBe(2);
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("region", { name: "Notifications" })).toBeHidden();
    expect(await page.evaluate(() => window.unityRequests.filter((request) => request.method === "unity.launch"))).toEqual([]);
});
