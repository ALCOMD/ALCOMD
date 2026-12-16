import { expect, test, type Page } from "@playwright/test";
import type { Operation } from "../../src/core-models";

test.beforeEach(async ({ page }) => {
    await page.goto("/tests/browser/utility-workspace.html?operationFollow=1");
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(1);
});

test("operation follow rejects a late DTO after changing the owned task", async ({ page }) => {
    await page.getByRole("button", { name: "Switch task", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(2);
    await resolve(page, 1, "running");
    await resolve(page, 0, "succeeded");
    await expect(page.locator(".operation-follow strong")).toHaveText("running");
    expect(await page.evaluate(() => window.followTerminals)).toEqual([]);
    await page.evaluate(() => window.coreEvents.emit("operation", "00000000-0000-4000-8000-000000000502", "operation.succeeded", 4));
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(3);
    expect(await page.evaluate(() => window.followReads[2]!.operationId)).toBe("00000000-0000-4000-8000-000000000502");
    await resolve(page, 2, "succeeded");
    await expect.poll(() => page.evaluate(() => window.followTerminals.length)).toBe(1);
});

test("operation follow binds in-flight results to the current client and stops on route cleanup", async ({ page }) => {
    await page.getByRole("button", { name: "Switch client", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(2);
    await resolve(page, 1, "running");
    await resolve(page, 0, "succeeded");
    await expect(page.locator(".operation-follow strong")).toHaveText("running");
    expect(await page.evaluate(() => window.followTerminals)).toEqual([]);
    await page.evaluate(() => window.coreEvents.emit("operation", "00000000-0000-4000-8000-000000000501", "operation.succeeded", 4));
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(3);
    await page.getByRole("button", { name: "Leave page", exact: true }).click();
    await resolve(page, 2, "succeeded");
    await expect(page.getByRole("status")).toHaveCount(0);
    expect(await page.evaluate(() => window.followTerminals)).toEqual([]);
});

test("operation follow explicitly retries the same known ID after an initial failure or a mismatched response", async ({ page }) => {
    await page.evaluate(() => window.followReads[0]!.reject({ code: "daemon_unavailable" }));
    await expect(page.getByRole("status")).toContainText("temporarily unavailable");
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(2);
    await resolve(page, 1, "succeeded", "00000000-0000-4000-8000-000000000599");
    await expect(page.getByRole("button", { name: "Retry", exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.followTerminals)).toEqual([]);
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(3);
    expect(await page.evaluate(() => window.followReads.map((read) => read.operationId))).toEqual(Array(3).fill("00000000-0000-4000-8000-000000000501"));
    await resolve(page, 2, "succeeded");
    await expect.poll(() => page.evaluate(() => window.followTerminals.length)).toBe(1);
    await expect(page.getByRole("status")).not.toContainText("temporarily unavailable");
});

async function resolve(page: Page, index: number, state: string, operationId?: string) {
    await page.evaluate(({ index, state, operationId }) => {
        const read = window.followReads[index]!;
        const value: Operation = { operationId: operationId ?? read.operationId, kind: "projects.create", state, revision: index + 2, createdAtMs: 1_700_000_000_000, updatedAtMs: 1_700_000_001_000 };
        read.resolve(value);
    }, { index, state, operationId });
}

test("one overall bar advances on progress alone, keeps parallel details and never fills on failure", async ({ page }) => {
    const follow = page.locator(".operation-follow");
    const bar = follow.getByRole("progressbar");
    async function sample(index: number, percent: number, state = "running") {
        await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(index + 1);
        await page.evaluate(({ index, percent, state }) => {
            const read = window.followReads[index]!;
            read.resolve({
                operationId: read.operationId, kind: "packages.apply", state,
                revision: state === "running" ? 2 : 3, createdAtMs: 100, updatedAtMs: 200,
                progress: {
                    phase: "preparing_packages", revision: percent === 36 ? 1 : 2, overallPercent: percent,
                    completed: 1, total: 3, unit: "packages", activeItems: state === "running" ? 2 : 0,
                    packageActivity: { downloading: 1, extracting: 1, verifying: 0 },
                    items: !read.details ? undefined : [
                        { packageId: "com.example.fast", stage: "ready", percent: 100, completed: 0 },
                        { packageId: "com.example.slow", stage: "downloading", percent: 20, completed: 10, total: 30 },
                        { packageId: "com.example.other", stage: "extracting", percent: 70, completed: 5, total: 30 }
                    ]
                }
            });
        }, { index, percent, state });
        await expect(bar).toHaveCount(1);
        await expect(bar).toHaveAttribute("aria-valuenow", String(percent));
        await expect(bar).toHaveAttribute("aria-valuemax", "100");
    }
    await sample(0, 36);
    await expect(follow).toContainText("1 of 3 packages ready");
    await expect(follow).toContainText("downloading 1");
    await expect(follow).toContainText("extracting 1");
    await expect(follow).not.toContainText("com.example.slow");
    await follow.getByRole("button", { name: "Show package progress" }).click();
    await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(2);
    await page.evaluate(() => window.followReads[1]!.reject({ code: "daemon_unavailable" }));
    await expect(follow).toContainText("temporarily unavailable");
    await expect(bar).toHaveAttribute("aria-valuenow", "36");
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    await sample(2, 36);
    await expect(follow).not.toContainText("temporarily unavailable");
    expect(await page.evaluate(() => window.followReads.map((read) => read.details))).toEqual([false, true, true]);
    await expect(follow).toContainText("com.example.slow");
    await page.evaluate(() => window.coreEvents.emit("operation", window.followReads[0]!.operationId, "operation.progress", 2));
    await sample(3, 52);
    await follow.getByRole("button", { name: "Hide package progress" }).click();
    await page.evaluate(() => window.coreEvents.emit("operation", window.followReads[0]!.operationId, "operation.failed", 3));
    await sample(4, 52, "failed");
    expect(await page.evaluate(() => window.followReads[4]!.details)).toBe(false);
    await expect(follow).toContainText("failed");
});

test("a task can show work done before the total is known, then become determinate", async ({ page }) => {
    const follow = page.locator(".operation-follow");
    const bar = follow.getByRole("progressbar");
    for (const index of [0, 1, 2]) {
        if (index) await page.evaluate(() => window.coreEvents.emit("operation", window.followReads[0]!.operationId, "operation.progress", 1));
        await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(index + 1);
        await page.evaluate(index => {
            const read = window.followReads[index]!;
            read.resolve({
                operationId: read.operationId, kind: "extensions.invoke", state: "running",
                revision: 1, createdAtMs: 100, updatedAtMs: 200,
                ...(index ? { progress: { phase: "extension_report", revision: index, unit: "files", completed: 120,
                    ...(index === 2 ? { total: 300, overallPercent: 40 } : {}) } } : {})
            });
        }, index);
        if (!index) await expect(follow).toContainText("The extension has not reported progress.");
        else await expect(follow).toContainText(index === 1 ? "Files and folders · 120" : "120 / 300");
        if (index < 2) await expect(bar).not.toHaveAttribute("aria-valuenow");
        else await expect(bar).toHaveAttribute("aria-valuenow", "40");
        await expect(bar).toHaveCount(1);
    }
});

test("inventory shows the measured count next to a busy bar", async ({ page }) => {
    await page.evaluate(() => {
        const read = window.followReads[0]!;
        read.resolve({
            operationId: read.operationId, kind: "projects.copy", state: "running",
            revision: 2, createdAtMs: 100, updatedAtMs: 200,
            progress: { phase: "accepted", waitingFor: "file_inventory", revision: 1, completed: 1248, unit: "files" }
        });
    });
    const follow = page.locator(".operation-follow");
    await expect(follow).toContainText("Counting files and folders");
    await expect(follow).toContainText("Files and folders · 1248");
    await expect(follow.getByRole("progressbar")).not.toHaveAttribute("aria-valuenow");
    await expect(follow).not.toContainText("%");
});

test("extension tasks expand their weighted children on demand without adding extra bars", async ({ page }) => {
    const follow = page.locator(".operation-follow");
    async function answer(index: number) {
        await expect.poll(() => page.evaluate(() => window.followReads.length)).toBe(index + 1);
        await page.evaluate((index) => {
            const read = window.followReads[index]!;
            read.resolve({
                operationId: read.operationId, kind: "extensions.invoke", state: "running",
                revision: 1, createdAtMs: 100, updatedAtMs: 200,
                progress: {
                    phase: "extension_report", revision: 4, overallPercent: 55,
                    completed: 1, total: 2, unit: "tasks",
                    children: !read.details ? undefined : [
                        { id: 1, title: "Read files", weight: 3, completed: 2, total: 5, unit: "files", percent: 40 },
                        { id: 2, title: "Write files", weight: 1, completed: 100, total: 100, unit: "percent", percent: 100 }
                    ]
                }
            });
        }, index);
    }
    await answer(0);
    await expect(follow.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "55");
    await expect(follow).toContainText("1 / 2");
    await expect(follow).not.toContainText("Read files");
    await follow.getByRole("button", { name: "Show subtasks" }).click();
    await answer(1);
    expect(await page.evaluate(() => window.followReads.map((read) => read.details))).toEqual([false, true]);
    await expect(follow.getByRole("listitem").first()).toContainText("Read files");
    await expect(follow.getByRole("listitem").first()).toContainText("40%");
    await expect(follow.getByRole("listitem").last()).toContainText("100%");
    await expect(follow.getByRole("progressbar")).toHaveCount(1);
    await follow.getByRole("button", { name: "Hide subtasks" }).click();
    await expect(follow).not.toContainText("Write files");
});

for (const unit of ["bytes", "files", "steps", "packages"] as const) {
    test(`Unity wait keeps Core's checkpoint and hides previous counts in ${unit}`, async ({ page }) => {
        await page.evaluate(unit => {
            const read = window.followReads[0]!;
            const count = unit === "bytes" ? 4096 : 3;
            read.resolve({
                operationId: read.operationId, kind: "projects.unity-migration", state: "running",
                revision: 2, createdAtMs: 100, updatedAtMs: 200,
                progress: { phase: "unity_started", waitingFor: "unity", revision: 2, overallPercent: 55, completed: count, total: count, unit }
            });
        }, unit);
        const follow = page.locator(".operation-follow");
        await expect(follow.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "55");
        await expect(follow).toContainText("Waiting for Unity to finish");
        await expect(follow).not.toContainText(/KiB|3 \/ 3|packages ready/);
    });
}
