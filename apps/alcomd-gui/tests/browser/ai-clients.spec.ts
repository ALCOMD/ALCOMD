import { expect, test } from "@playwright/test";

test("Register an AI client, issue its credential once, and revoke it after confirmation", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fsettings&state=ready");
    await page.getByRole("button", { name: "Clients", exact: true }).click();
    const ai = page.getByRole("region", { name: "AI clients", exact: true });
    await ai.getByRole("textbox", { name: "Client name" }).fill("Local assistant");
    await ai.getByRole("button", { name: "Register client" }).click();
    const dialog = page.locator("md-dialog[open]");
    await expect(dialog.getByText("Local assistant", { exact: true })).toBeVisible();
    await dialog.getByRole("button", { name: "Confirm", exact: true }).click();
    const row = ai.locator(".settings-row").filter({ hasText: "Local assistant" });
    await row.getByRole("button", { name: "Issue credential" }).click();
    await dialog.getByRole("button", { name: "Confirm", exact: true }).click();
    await expect(dialog.getByText("browser-fixture-one-time-credential")).toBeVisible();
    await dialog.getByRole("button", { name: "Close", exact: true }).click();
    await expect(page.getByText("browser-fixture-one-time-credential", { exact: true })).toHaveCount(0);
    await expect(ai.getByText("browser-fixture-one-time-credential")).toHaveCount(0);
    await row.getByRole("button", { name: "Revoke client" }).click();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(page.getByText("Revoking this client permanently ends its access.", { exact: true })).toHaveCount(0);
    await row.getByRole("button", { name: "Revoke client" }).click();
    await dialog.getByRole("button", { name: "Confirm", exact: true }).click();
    await expect(row.getByText("Revoked", { exact: true })).toBeVisible();
    await expect(ai.getByText("Core connections (0)", { exact: true })).toBeVisible();
    await expect(ai.getByText("Transport status · available", { exact: true })).toBeVisible();
});

test("Review the original management request before applying its change", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fsettings&state=ready");
    await page.getByRole("button", { name: "Clients", exact: true }).click();
    const ai = page.getByRole("region", { name: "AI clients", exact: true });
    const dialog = page.locator("md-dialog[open]");
    await ai.getByRole("textbox", { name: "Client name" }).fill("Reviewed assistant");
    await ai.getByRole("button", { name: "Register client" }).click();
    await dialog.getByRole("button", { name: "Submit for approval" }).click();
    await expect(ai.getByRole("button", { name: "Issue credential" })).toHaveCount(0);
    await ai.locator(".settings-row").filter({ hasText: "local:owner · Pending" }).getByRole("button", { name: "Review request" }).click();
    await expect(dialog.getByText("Reviewed assistant", { exact: true })).toBeVisible();
    await dialog.getByRole("button", { name: "Approve request" }).click();
    await expect(ai.getByText("local:owner · Approved")).toBeVisible();
    await expect(ai.locator(".settings-row").filter({ hasText: "Reviewed assistant" }).getByRole("button", { name: "Issue credential" })).toBeVisible();
});

for (const unavailable of [false, true]) {
    test(`Settings shows AI registrations at the deadline while runtime is pending (${unavailable ? "unavailable" : "available"} runtime)`, async ({ page }) => {
        await page.clock.install();
        await page.addInitScript(() => {
            window.clientReadGate = method => method === "aiRuntimeSnapshot"
                ? new Promise<void>(resolve => window.addEventListener("release-ai-runtime", () => resolve(), { once: true }))
                : Promise.resolve();
        });
        await page.goto(`/browser-harness.html?route=%2Fsettings%2Fgeneral&state=ready&seedAiLoading=1&aiConnection=1${unavailable ? "&aiRuntimeUnavailable=1" : ""}`);
        const general = page.getByRole("button", { name: "General", exact: true });
        await expect(general).toHaveAttribute("aria-pressed", "true");
        await expect(page.getByRole("textbox", { name: "Default project location", exact: true })).toBeVisible();
        await page.clock.pauseAt(await page.evaluate(() => Date.now() + 1_000));

        const clients = page.getByRole("button", { name: "Clients", exact: true });
        await clients.dispatchEvent("pointerdown", { pointerType: "mouse", isPrimary: true, button: 0, composed: true });
        const clientMethods = ["aiClientsList", "aiRuntimeSnapshot", "clientsList"];
        const activeReads = () => page.evaluate(methods => window.coreEvents.rpcRequests.map(({ method }) => method)
            .filter(method => methods.includes(method)).sort(), clientMethods);
        await expect.poll(activeReads).toEqual(clientMethods);
        await clients.evaluate((button: HTMLElement) => button.click());
        await page.clock.runFor(99);
        await expect(general).toHaveAttribute("aria-pressed", "true");

        await page.clock.runFor(1);
        await expect(clients).toHaveAttribute("aria-pressed", "true");
        const clientsSection = page.getByRole("region", { name: "AI clients", exact: true });
        const connected = clientsSection.locator(".settings-row").filter({ has: page.getByText("Connected assistant", { exact: true }) });
        const offline = clientsSection.locator(".settings-row").filter({ has: page.getByText("Offline assistant", { exact: true }) });
        await expect(connected.getByRole("group", { name: "Connections", exact: true }).getByText("Loading", { exact: true })).toBeVisible();
        await expect(offline.getByRole("group", { name: "Connections", exact: true }).getByText("Loading", { exact: true })).toBeVisible();
        const row = await connected.elementHandle();

        await page.clock.resume();
        await page.evaluate(() => window.dispatchEvent(new Event("release-ai-runtime")));
        if (unavailable) {
            await expect(connected.getByRole("group", { name: "Connections", exact: true }).getByText("Unknown", { exact: true })).toBeVisible();
            await expect(offline.getByRole("group", { name: "Connections", exact: true }).getByText("Unknown", { exact: true })).toBeVisible();
        } else {
            await expect(connected.getByText("mcp-connection-fixture", { exact: true })).toBeVisible();
            await expect(offline.getByRole("group", { name: "Connections", exact: true }).getByText("0", { exact: true })).toBeVisible();
        }
        expect(await connected.evaluate((current, first) => current === first, row)).toBe(true);
        expect(await activeReads()).toEqual(clientMethods);
    });
}

test("AI refresh keeps the registration rows while replacing the pending runtime read", async ({ page }) => {
    await page.addInitScript(() => {
        let runtimes = 0;
        window.clientReadGate = method => {
            if (method !== "aiRuntimeSnapshot") return Promise.resolve();
            const eventName = `release-ai-runtime-${++runtimes}`;
            return new Promise<void>(resolve => window.addEventListener(eventName, () => resolve(), { once: true }));
        };
    });
    await page.goto("/browser-harness.html?route=%2Fsettings%2Fclients&state=ready&seedAiLoading=1&aiConnection=1");
    const clients = page.getByRole("region", { name: "AI clients", exact: true });
    const connected = clients.locator(".settings-row").filter({ has: page.getByText("Connected assistant", { exact: true }) });
    const loading = connected.getByRole("group", { name: "Connections", exact: true }).getByText("Loading", { exact: true });
    await expect(loading).toBeVisible();
    const row = await connected.elementHandle();
    const refresh = clients.locator(":scope > md-text-button").getByRole("button", { name: "Refresh list", exact: true });
    await refresh.click();
    await expect(refresh).toBeDisabled();
    await expect.poll(() => page.evaluate(() => window.coreEvents.rpcRequests.filter(({ method }) => method === "aiRuntimeSnapshot").length)).toBe(2);

    await page.evaluate(async () => {
        window.dispatchEvent(new Event("release-ai-runtime-1"));
        await new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    });
    await expect(loading).toBeVisible();
    await expect(refresh).toBeDisabled();

    await page.evaluate(() => window.dispatchEvent(new Event("release-ai-runtime-2")));
    await expect(connected.getByText("mcp-connection-fixture", { exact: true })).toBeVisible();
    await expect(refresh).toBeEnabled();
    expect(await connected.evaluate((current, first) => current === first, row)).toBe(true);
});
