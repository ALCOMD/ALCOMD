import { expect, test, type Page } from "@playwright/test";
import type { ExtensionPageResult, ExtensionPagesDispatchParams } from "@alcomd/sdk";
import { acceptPage, supportsPage } from "../../src/extension-pages";
import { createTranslator } from "../../src/i18n";

const id = "com.vrclearn.discord";
const route = "/extensions/" + id + "/ui/";
const open = (page: Page, extra = "") => page.goto("/browser-harness.html?route=" + route + "main&motion=reduced" + extra);
const calls = (page: Page, method: string) => page.evaluate((key) => window.extensionPages.requests.filter((request) => request.method === key).map((request) => request.params), method);
const save = (page: Page) => page.getByRole("button", { name: "Save", exact: true });
const input = (page: Page) => page.getByLabel("Refresh interval seconds");
const dialog = (page: Page) => page.locator("md-dialog[open]");
const pageButton = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

test("session identity and semantic validation reject crossed replies, revision rollback and malformed component data", () => {
    const identity = { extensionId: id, pageId: "main", sessionId: "fixture" };
    const result: ExtensionPageResult = { ...identity, revision: 4, nodes: [{ type: "text", id: "message", text: "hello" }] };
    expect(acceptPage(result, identity, 4).result).toBe(result);
    for (const changes of [
        { extensionId: "org.example.other" }, { pageId: "unknown" }, { sessionId: "other" }, { revision: 3 },
        { nodes: result.nodes.concat(result.nodes) },
        { nodes: [{ id: "table", type: "table", columns: ["Left", "Right"], rows: [["one"]] }] },
        { nodes: [{ id: "value", type: "progress", label: "Working", value: 1.2 }] },
        { nodes: [{ id: "text", type: "unsupported" }] }
    ]) {
        expect(() => acceptPage({ ...result, ...changes } as ExtensionPageResult, identity, 4)).toThrow();
    }
    expect(supportsPage({ id: "a", title: "A", components: ["table", "file"] })).toBe(true);
    expect(supportsPage({ id: "b", title: "B", components: ["unsupported"] })).toBe(false);
});

test("empty display text preserves the page receipt without relaxing identifiers", () => {
    const identity = { extensionId: id, pageId: "main", sessionId: "fixture" };
    const result: ExtensionPageResult = {
        ...identity, revision: 2, operationId: "8dc9f624-69cd-4bc5-94c4-050fb60e9a52",
        nodes: [{ type: "section", id: "summary", title: "", children: [
            { type: "detail", id: "detail", label: " ", value: "status" },
            { type: "button", id: "submit", label: "", action: "save" },
            { type: "table", id: "table", columns: [""], rows: [["value"]] }
        ] }]
    };
    expect(acceptPage(result, identity, 1).result).toBe(result);
    for (const invalid of [{ id: "" }, { action: " " }, { label: null }]) {
        const node = { type: "button", id: "submit", label: "", action: "save", ...invalid };
        expect(() => acceptPage({ ...result, nodes: [node] } as ExtensionPageResult, identity, 1)).toThrow();
    }
});

test("two pages keep independent sessions, revision-bound pagination, refresh, back and forward in one window", async ({ page, context }) => {
    await open(page);
    await expect(input(page)).toHaveValue("15");
    await pageButton(page, "Refresh").click();
    await expect.poll(() => calls(page, "refresh")).toEqual([{ extensionId: id, pageId: "main", sessionId: "fixture-1" }]);
    await pageButton(page, "Utilities").click();
    await expect(page.getByRole("cell", { name: "Codex desktop" })).toBeVisible();
    await expect.poll(() => calls(page, "close")).toEqual([{ extensionId: id, pageId: "main", sessionId: "fixture-1" }]);
    await pageButton(page, "Next page").focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("cell", { name: "Example" })).toBeVisible();
    await pageButton(page, "Previous page").click();
    await expect(page.getByRole("cell", { name: "Codex desktop" })).toBeVisible();
    const writes = await calls(page, "dispatch") as ExtensionPagesDispatchParams[];
    expect(writes.map(({ pageId, sessionId, action, expectedRevision }) => [pageId, sessionId, action, expectedRevision])).toEqual([
        ["tools", "fixture-2", "next", 1], ["tools", "fixture-2", "previous", 2]
    ]);
    expect(writes[0]!.idempotencyKey).not.toBe(writes[1]!.idempotencyKey);
    await page.goBack();
    await expect(input(page)).toHaveValue("15");
    await page.goForward();
    await expect(page.getByRole("heading", { name: "Client Inspector" })).toBeVisible();
    expect(context.pages()).toHaveLength(1);
    expect(await calls(page, "open")).toHaveLength(4);
});

test("draft protection covers edits, in-app routes, reopen, original Windows paths and keyboard submit", async ({ page }) => {
    await open(page);
    await pageButton(page, "Select").click();
    await expect(page.getByLabel("Text file")).toHaveValue("C:/fixture/example.txt");
    const path = "\\\\?\\C:\\Fixture\\拡張機能\\Lines.txt";
    await page.getByLabel("Text file").fill(path);
    await input(page).fill("42");
    await expect(pageButton(page, "Refresh")).toBeDisabled();
    await pageButton(page, "Utilities").click();
    await dialog(page).getByRole("button", { name: "Keep editing" }).click();
    await expect(input(page)).toHaveValue("42");
    await pageButton(page, "Reopen page").click();
    await dialog(page).getByRole("button", { name: "Cancel" }).click();
    await save(page).focus();
    await page.keyboard.press("Enter");
    await expect.poll(() => calls(page, "dispatch")).toHaveLength(1);
    expect((await calls(page, "dispatch"))[0]).toMatchObject({ expectedRevision: 1, values: { enabled: true, interval: "42", package: path }, action: "save" });
    await expect(pageButton(page, "Refresh")).toBeEnabled();
});

for (const code of ["revision_conflict", "extension_page_session_stale", "extension_quarantined", "extension_action_invalid", "daemon_unavailable", "write_outcome_unknown"]) {
    test(`a failed action keeps the draft and never resubmits after ${code}`, async ({ page }) => {
        await open(page);
        await input(page).fill("72");
        await page.evaluate((failure) => window.extensionPages.fail(failure), code);
        await save(page).click();
        await expect(page.getByRole("alert").filter({ hasText: code })).toBeVisible();
        await expect(page.locator("body")).not.toContainText("hidden internal data");
        await expect(input(page)).toHaveValue("72");
        await pageButton(page, code === "daemon_unavailable" ? "Reconnect" : "Reopen page").click();
        await dialog(page).getByRole("button", { name: "Discard changes" }).click();
        await expect(input(page)).toHaveValue("15");
        expect(await calls(page, "dispatch")).toHaveLength(1);
    });
}

test("a busy receipt lookup retains the original action until it settles", async ({ page }) => {
    await open(page);
    await input(page).fill("72");
    await page.evaluate(() => window.extensionPages.fail("write_outcome_unknown"));
    await save(page).click();
    await expect(pageButton(page, "Retry")).toBeVisible();
    const [original] = await calls(page, "dispatch");
    await page.evaluate(() => window.extensionPages.fail("extension_busy"));
    await pageButton(page, "Retry").click();
    await expect(page.getByRole("alert").filter({ hasText: "extension_busy" })).toBeVisible();
    await expect(save(page)).toBeDisabled();
    await pageButton(page, "Retry").click();
    await expect(pageButton(page, "Retry")).toHaveCount(0);
    expect(await calls(page, "dispatch")).toEqual([original, original, original]);
});

test("a disabled page can recover only the original dispatch", async ({ page }) => {
    await open(page);
    await input(page).fill("72");
    await page.evaluate(() => window.extensionPages.fail("write_outcome_unknown"));
    await save(page).click();
    await expect(pageButton(page, "Retry")).toBeVisible();
    const [original] = await calls(page, "dispatch");
    await page.evaluate(() => {
        window.extensionPages.disabled = true;
        window.coreEvents.invalidateExtensions();
    });
    await expect(page.getByRole("alert").filter({ hasText: "extension_not_enabled" })).toBeVisible();
    await pageButton(page, "Retry").click();
    await expect.poll(() => calls(page, "dispatch")).toEqual([original, original]);
    await expect(pageButton(page, "Retry")).toHaveCount(0);
    await expect(save(page)).toBeDisabled();
    await expect(pageButton(page, "Refresh")).toBeDisabled();
    expect(await calls(page, "open")).toHaveLength(1);
});

test("late route completion cannot replace a new page or clear its draft", async ({ page }) => {
    await open(page);
    await expect(save(page)).toBeVisible();
    await page.evaluate(() => window.extensionPages.hold("open"));
    await pageButton(page, "Utilities").click();
    await expect.poll(() => calls(page, "open")).toHaveLength(2);
    await pageButton(page, "Extension detail").click();
    await expect(page.getByRole("heading", { name: "Extension detail", level: 1 })).toBeVisible();
    await page.evaluate(() => window.extensionPages.release("open"));
    await expect.poll(() => calls(page, "close")).toHaveLength(2);
    await expect(page.getByRole("heading", { name: "Client Inspector" })).toHaveCount(0);
});

test("an unsupported component disables only its own page", async ({ page }) => {
    await open(page, "&unsupported-page=1");
    await expect(input(page)).toBeVisible();
    await expect(pageButton(page, "Utilities")).toBeDisabled();
    await pageButton(page, "Extension detail").click();
    await expect(pageButton(page, "Workspace")).toBeEnabled();
    await expect(pageButton(page, "Utilities · Unsupported page")).toBeDisabled();
    expect(await calls(page, "open")).toHaveLength(1);
});

for (const locale of ["en-US", "zh-CN", "ja-JP"] as const) {
    test(`narrow scaled extension views in ${locale} use localized controls and preserve publisher labels`, async ({ page }) => {
        const t = createTranslator(locale);
        await page.setViewportSize({ width: 720, height: 600 });
        await open(page, "&locale=" + locale + "&theme-mode=dark");
        await page.evaluate(() => { document.documentElement.style.zoom = "1.25"; });
        await expect(pageButton(page, t("Reopen page"))).toBeVisible();
        await expect(input(page)).toHaveValue("15");
        await expect.poll(async () => (await calls(page, "open")).at(-1)).toMatchObject({ locale });
        expect(await page.locator(".extension-surface").evaluate((element) => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
    });
}
