import type { OperationLogEntry } from "@alcomd/sdk";
import { expect, test } from "@playwright/test";

const fixtureRecord = (sequence: number, actor: string): OperationLogEntry => ({
    principalId: "builtin:local-owner", source: "core_execution",
    sequence, actor, entryId: `11111111-1111-4111-8111-${String(sequence).padStart(12, "0")}`,
    executionId: "22222222-2222-4222-8222-222222222222", occurredAtMs: 1793937600000 + sequence,
    action: "projects.register", step: "inspect_project", outcome: "succeeded",
    target: { kind: "project", name: `Fixture project ${sequence}`, path: `C:\\Isolated\\项目 ${sequence}` }
});

test("extension history opens related records from Core and returns to the filtered row", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/logs&state=ready");
    await expect(page.getByText("No logs yet", { exact: true })).toBeVisible();
    const extension = {
        extensionId: "dev.example.import", version: "1.0.0", packageDigest: "a".repeat(64),
        displayName: "Asset import", localizedNames: { "zh-CN": "素材导入" }
    };
    const root = "33333333-3333-4333-8333-333333333333";
    const child = "44444444-4444-4444-8444-444444444444";
    const history = Array.from({ length: 620 }, (_, i) => fixtureRecord(i + 1, "GUI"));
    history[0] = { ...fixtureRecord(1, "CLI"), source: "core_observation", extension,
        executionId: root, action: "extensions.invoke", step: "dispatched", outcome: "started" };
    history[1] = { ...fixtureRecord(2, "CLI"), extension, executionId: child, parentExecutionId: root, details: "Child match" };
    history[2] = { ...fixtureRecord(3, "CLI"), source: "core_observation", extension,
        executionId: root, action: "extensions.invoke", step: "interrupted", outcome: "unknown" };
    await page.evaluate((entries) => window.fixtureLogs.replace(entries), history);
    const table = page.getByRole("table", { name: "Logs", exact: true });
    await expect(table.locator("tbody tr")).toHaveCount(100);
    await page.getByRole("combobox", { name: "Extension", exact: true }).click();
    await page.getByRole("option", { name: extension.extensionId }).click();
    await expect(table.locator("tbody tr")).toHaveCount(3);
    await page.getByRole("combobox", { name: "Record source" }).click();
    await page.getByRole("option", { name: "Core execution", exact: true }).click();
    const search = page.getByRole("searchbox", { name: "Search logs" });
    await search.fill("Child match");
    await expect(table.locator("tbody tr")).toHaveCount(1);
    await expect(table).toContainText("Asset import 1.0.0");
    await table.getByRole("button", { name: "View related operations" }).click();
    await expect(table.getByText("Selected record")).toBeVisible();
    await expect(table.locator("tr.operation-log-match")).toContainText(child);
    await expect(table).toContainText("Dispatched");
    await expect(table).toContainText("Outcome unknown");
    expect(await page.evaluate(() => window.fixtureLogs.reads.at(-1)?.filter)).toEqual({ relatedExecutionId: child });
    await page.getByRole("button", { name: "Back to logs" }).click();
    await expect(search).toHaveValue("Child match");
    await expect(table.locator("tbody tr")).toHaveCount(1);
    await expect(table).toContainText(child);
});

test("Core change adds records with their initiator; idle time does not read again", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&state=ready");
    const primary = page.getByRole("navigation", { name: "Primary", exact: true });
    const entry = primary.locator('[title="Settings"] + [title="Logs"]');
    await entry.click();
    await expect(page.getByRole("heading", { name: "Logs", exact: true })).toBeVisible();
    await expect(entry).toHaveAttribute("data-aria-current", "page");
    await expect(page.getByText("No logs yet", { exact: true })).toBeVisible();
    await page.evaluate((records) => window.fixtureLogs.replace(records), [fixtureRecord(1, "GUI"), fixtureRecord(2, "CLI"), fixtureRecord(3, "MCP")]);
    const log = page.getByRole("table", { name: "Logs", exact: true });
    await expect(log.locator("tbody tr")).toHaveCount(3);
    for (const [sequence, actor] of [[1, "GUI"], [2, "CLI"], [3, "MCP"]] as const) {
        await expect(log.locator("tr").filter({ hasText: `Fixture project ${sequence}` })).toContainText(actor);
    }
    const before = await page.evaluate(() => window.fixtureLogs.reads.length);
    await page.clock.install();
    await page.clock.fastForward(12_000);
    expect(await page.evaluate(() => window.fixtureLogs.reads.length)).toBe(before);
});

test("a settled log preload renders the saved reading window in its first commit", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/logs&state=ready");
    await expect(page.getByText("No logs yet", { exact: true })).toBeVisible();
    const records = Array.from({ length: 155 }, (_, index) => fixtureRecord(index + 1, "CLI"));
    await page.evaluate((entries) => window.fixtureLogs.replace(entries), records);
    const log = page.getByRole("table", { name: "Logs", exact: true });
    await expect(log.locator("tbody tr")).toHaveCount(100);
    const viewport = page.locator(".operation-log-list [data-overlayscrollbars-viewport]").first();
    await viewport.evaluate((element) => new Promise<void>((resolve) => {
        element.addEventListener("scroll", () => resolve(), { once: true });
        element.scrollTop = 900;
    }));

    const primary = page.getByRole("navigation", { name: "Primary", exact: true });
    const entry = primary.locator('[title="Logs"]');
    await primary.locator('[title="Projects"]').click();
    await expect(page.getByRole("heading", { name: "Projects", exact: true })).toBeVisible();
    const before = await page.evaluate(() => window.fixtureLogs.reads.length);
    await entry.hover();
    await expect.poll(() => page.evaluate(() => window.fixtureLogs.reads.length)).toBe(before + 1);
    const firstSequence = await page.evaluate(() => window.fixtureLogs.reads.at(-1)?.beforeSequence);
    expect(firstSequence).toBeGreaterThan(100);
    expect(firstSequence).toBeLessThan(155);

    await page.evaluate(() => {
        const canvas = document.getElementById("main-content")!;
        const observer = new MutationObserver(() => {
            const list = canvas.querySelector(".operation-log-list");
            if (!list) return;
            canvas.dataset.firstLogPending = list.getAttribute("aria-busy") ?? "";
            canvas.dataset.firstLogRow = list.querySelector("tbody tr[data-row-key]")?.textContent ?? "";
            observer.disconnect();
        });
        observer.observe(canvas, { childList: true, subtree: true });
    });
    await entry.evaluate((button: HTMLElement) => button.click());
    const canvas = page.locator("#main-content");
    await expect(canvas).toHaveAttribute("data-first-log-pending", "false");
    await expect(canvas).toHaveAttribute("data-first-log-row", new RegExp(`Fixture project ${firstSequence! - 1}`));
    await expect(log.getByText(`Fixture project ${firstSequence! - 1}`, { exact: true })).toBeVisible();
    await page.getByRole("combobox", { name: "Initiator" }).click();
    await expect(page.getByRole("option", { name: "CLI", exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.fixtureLogs.reads.length)).toBe(before + 1);
});

test("a planned log entry reveals its original snapshot through the same details panel", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/logs&state=ready");
    await expect(page.getByText("No logs yet", { exact: true })).toBeVisible();
    const snapshot = JSON.stringify({ mutations: [{ kind: "install", packageId: "com.example.avatar" }] }, null, 2);
    await page.evaluate((records) => window.fixtureLogs.replace(records), [
        { ...fixtureRecord(1, "CLI"), action: "packages.install", step: "planned", details: snapshot },
        { ...fixtureRecord(2, "CLI"), details: "Manifest inspected" },
        { ...fixtureRecord(3, "CLI"), action: "packages.install", step: "planned" }
    ]);

    const table = page.getByRole("table", { name: "Logs", exact: true });
    const plan = table.getByRole("row").filter({ hasText: "Fixture project 1" });
    const view = plan.getByRole("button", { name: "View original plan", exact: true });
    await expect(view).toHaveAttribute("aria-expanded", "false");
    await expect(table.getByRole("button", { name: "View original plan", exact: true })).toHaveCount(1);
    await expect(table.getByRole("row").filter({ hasText: "Fixture project 2" }).getByRole("button", { name: "Details", exact: true })).toBeVisible();
    await expect(plan.locator("pre")).toHaveCount(0);
    await view.click();
    await expect(plan.getByRole("button", { name: "Hide details", exact: true })).toHaveAttribute("aria-expanded", "true");
    await expect(plan.locator("pre")).toHaveText(snapshot);
});

test("scrolling automatically reads older history on the same page", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/logs&state=ready");
    await expect(page.getByText("No logs yet", { exact: true })).toBeVisible();
    const records = Array.from({ length: 126 }, (_, index) => fixtureRecord(index + 1, "CLI"));
    await page.evaluate((entries) => window.fixtureLogs.replace(entries), records);
    const table = page.getByRole("table", { name: "Logs", exact: true });
    await expect(table.locator("tbody tr")).toHaveCount(100);
    const viewport = page.locator(".operation-log-list [data-overlayscrollbars-viewport]").first();
    await viewport.evaluate((element) => { element.scrollTop = element.scrollHeight; });
    await expect(table.locator("tbody tr")).toHaveCount(126);
    await expect(table.getByText("Fixture project 1", { exact: true })).toHaveCount(1);
    const cursors = await page.evaluate(() => window.fixtureLogs.reads.map((request) => request.beforeSequence));
    expect(cursors).toContain(27);
    await expect(page.getByRole("tab")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Load more", exact: true })).toHaveCount(0);
});

test("the log page combines Core filters and finds actors and records beyond the loaded window", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/logs&state=ready");
    await expect(page.getByText("No logs yet", { exact: true })).toBeVisible();
    const gui = "Local IPC · alcomd-gui";
    const cli = "Local IPC · alcomd-cli";
    const external = "Local IPC · 第三方客户端";
    const records = Array.from({ length: 103 }, (_, index) => fixtureRecord(index + 1, gui));
    records[0] = { ...fixtureRecord(1, cli), action: "projects.refreshAll", outcome: "failed", details: "Manifest missing" };
    records[1] = fixtureRecord(2, external);
    records[100] = { ...fixtureRecord(101, cli), outcome: "failed", details: "Manifest missing" };
    records[101] = { ...fixtureRecord(102, cli), details: "Manifest validated" };
    records[102] = { ...fixtureRecord(103, gui), outcome: "failed", details: "Manifest missing" };
    await page.evaluate((entries) => window.fixtureLogs.replace(entries), records);

    const table = page.getByRole("table", { name: "Logs", exact: true });
    await expect(table.locator("tbody tr")).toHaveCount(100);
    const toolbar = page.getByRole("group", { name: "Log filters" });
    const initiator = toolbar.getByRole("combobox", { name: "Initiator" });
    await initiator.click();
    await expect(page.getByRole("option", { name: gui, exact: true })).toBeVisible();
    await expect(page.getByRole("option", { name: cli, exact: true })).toBeVisible();
    await page.getByRole("option", { name: external, exact: true }).click();
    await expect(table.getByText("Fixture project 2", { exact: true })).toBeVisible();
    await initiator.click();
    await page.getByRole("option", { name: "All initiators", exact: true }).click();
    const search = page.locator(".page-header").getByRole("searchbox", { name: "Search logs" });
    await search.fill("MANIFEST");
    await expect(table.locator("tbody tr")).toHaveCount(4);
    await toolbar.getByRole("combobox", { name: "Initiator" }).click();
    await page.getByRole("option", { name: cli, exact: true }).click();
    await expect(table.locator("tbody tr")).toHaveCount(3);
    await toolbar.getByRole("combobox", { name: "Status" }).click();
    await page.getByRole("option", { name: "Failed", exact: true }).click();
    await expect(table.locator("tbody tr")).toHaveCount(2);
    const operationType = toolbar.getByRole("combobox", { name: "Operation type" });
    await operationType.click();
    await page.getByRole("option", { name: "Read", exact: true }).click();
    await expect(table.locator("tbody tr")).toHaveCount(1);
    await expect(table.getByText("Fixture project 1", { exact: true })).toBeVisible();
    await operationType.click();
    await page.getByRole("option", { name: "Write", exact: true }).click();
    await expect(table.locator("tbody tr")).toHaveCount(1);
    await expect(table.getByText("Fixture project 101", { exact: true })).toBeVisible();
    await search.fill("c:\\isolated\\项目 101");
    await expect(table.getByText("Fixture project 101", { exact: true })).toBeVisible();
    await search.fill("absent from Core history");
    await expect(table.getByText("No matching logs")).toBeVisible();
    await search.clear();
    await expect(table.getByText("Fixture project 101", { exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.fixtureLogs.reads.at(-1)?.filter))
        .toEqual({ actor: cli, outcome: "failed", type: "write" });
});
