import { expect, test, type Page } from "@playwright/test";
import type { OnboardingProgress } from "../../src/onboarding-progress";
import { ONBOARDING_OPERATION, ONBOARDING_VRCHAT } from "./h4-management-client";

const fixture = "/browser-harness.html?onboarding-fixture=";
const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const next = (page: Page) => page.getByRole("button", { name: "Next", exact: true }).click();
const finishSetup = (page: Page) => page.getByRole("main").getByRole("button", { name: "Finish", exact: true }).click();
const dialogWithHeading = (page: Page, name: string) => page.locator("md-dialog").filter({ has: page.locator("[slot=headline]").filter({ hasText: name }) });
const requests = (page: Page, method: string) => page.evaluate((name) =>
    window.h4Management.requests.filter((request) => request.method === name), method);

async function seed(page: Page, progress: OnboardingProgress) {
    await page.addInitScript((saved) => {
        if (localStorage.getItem("fixture-onboarding") === null) localStorage.setItem("fixture-onboarding", JSON.stringify(saved));
    }, progress);
}

async function chooseVrchat(page: Page, mode = "fresh", extra = "") {
    await page.goto(`${fixture}${mode}${extra}`);
    await expect(heading(page, "Welcome to ALCOMD")).toBeVisible();
    await next(page);
    await page.getByRole("radio", { name: "VRChat projects" }).click();
    await expect(page.getByRole("list", { name: "Setup progress" }).getByRole("listitem")).toHaveCount(5);
    expect(await requests(page, "extensions.inspectSource")).toHaveLength(0);
}

test("general setup resumes its saved steps and leaves the desktop link queued until projects open", async ({ page }) => {
    const url = `${fixture}fresh&desktop-link-fixture=repository`;
    await page.goto(url);
    await expect(heading(page, "Welcome to ALCOMD")).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("navigation")).toHaveCount(0);
    const progress = page.getByRole("list", { name: "Setup progress" });
    const previous = page.getByRole("button", { name: "Previous", exact: true });
    const work = page.getByRole("main", { name: "Welcome to ALCOMD", exact: true });
    await expect(previous).toBeDisabled();
    await expect(progress.locator('[aria-current="step"]')).toHaveText(/Appearance/);
    const sidebar = (await progress.boundingBox())!;
    expect(sidebar.x + sidebar.width).toBeLessThanOrEqual((await work.boundingBox())!.x);
    await next(page);
    await expect(previous).toBeEnabled();
    await expect(progress.locator('[aria-current="step"]')).toHaveText(/Project purpose/);
    await expect(progress.getByRole("listitem").filter({ hasText: "Appearance" })).toHaveAttribute("data-completed", "true");
    await page.getByRole("radio", { name: "General projects" }).click();
    await expect(progress.getByText("VRChat Resources")).toHaveCount(0);
    await next(page);
    await expect(heading(page, "Import existing data")).toBeVisible();
    await next(page);
    await expect(heading(page, "Unity Hub")).toBeVisible();
    await page.goto(url);
    await expect(heading(page, "Unity Hub")).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await previous.click();
    await expect(heading(page, "Import existing data")).toBeVisible();
    await next(page);
    await next(page);
    await expect(heading(page, "Project and backup folders")).toBeVisible();
    await expect(previous).toBeEnabled();
    await next(page);
    await expect(heading(page, "Get started with ALCOMD")).toBeFocused();
    await page.goto(url);
    await expect(heading(page, "Get started with ALCOMD")).toBeFocused();
    await expect(page.getByRole("button", { name: "Next", exact: true })).toHaveCount(0);
    await finishSetup(page);
    await expect(page).toHaveURL(/\/projects$/);
    await expect(dialogWithHeading(page, "Add repository")).toBeVisible();
    expect(await requests(page, "extensions.inspectSource")).toHaveLength(0);
    await page.goto(`${fixture}fresh`);
    await expect(heading(page, "Welcome to ALCOMD")).toHaveCount(0);
    await expect.poll(() => requests(page, "projects.list").then((calls) => calls.length)).toBeGreaterThan(0);
});

test("setup shows language and theme separately and does not offer an animation setting", async ({ page }) => {
    await page.goto(`${fixture}fresh&motion=reduced&theme-mode=dark`);
    const appearance = page.getByRole("region", { name: "Appearance", exact: true });
    const theme = page.getByRole("region", { name: "Theme", exact: true });
    await expect(appearance.getByRole("combobox", { name: "Language", exact: true })).toBeVisible();
    await expect(theme.locator("#theme-mode")).toHaveJSProperty("value", "dark");
    await expect(page.getByRole("combobox", { name: "GUI animation", exact: true })).toHaveCount(0);
    await expect(page.getByText(/Manage your projects, packages and templates in one place/)).toHaveCount(0);
    const dialog = dialogWithHeading(page, "Restore defaults").and(page.locator("md-dialog[open]"));
    await appearance.getByRole("button", { name: "Restore defaults", exact: true }).click();
    await dialog.getByRole("button", { name: "Restore defaults", exact: true }).click();
    await expect(appearance.locator("#settings-locale")).toHaveJSProperty("value", "system");
    await expect(theme.locator("#theme-mode")).toHaveJSProperty("value", "dark");
    await expect(dialog).toHaveCount(0);
    await theme.getByRole("button", { name: "Restore defaults", exact: true }).click();
    await dialog.getByRole("button", { name: "Restore defaults", exact: true }).click();
    await expect(theme.locator("#theme-mode")).toHaveJSProperty("value", "system");
    await expect(page.locator("html")).toHaveAttribute("data-motion", "reduced");
    expect(await page.evaluate(() => window.settingsRequests.map(({ update }) => update))).toEqual([
        { locale: "system" },
        { appearance: { mode: "system" } },
    ]);
});

test("Local data removal announces automatic restart before confirmation", async ({ page }) => {
    await page.goto("/browser-harness.html");
    await page.evaluate(() => localStorage.setItem("fixture-onboarding", JSON.stringify({
        completed: ["appearance", "import", "unityHub", "directories", "finish"], purpose: "general", pendingInstall: null,
    })));
    await page.goto(`${fixture}reset-fails&route=/settings`);
    const trigger = page.getByRole("button", { name: "Delete local app data and restart…" });
    await trigger.click();
    const dialog = dialogWithHeading(page, "Delete local app data and restart?");
    await expect(dialog).toContainText("Export templates you want to keep first.");
    await expect(dialog.getByText("The app will restart automatically and open the setup guide.")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Delete and exit" })).toHaveCount(0);
    const cancel = dialog.getByRole("button", { name: "Cancel", exact: true });
    await expect(cancel).toBeFocused();
    await cancel.click();
    await expect(trigger).toBeFocused();
    await page.evaluate(() => {
        Object.assign(window, { __TAURI_INTERNALS__: { invoke: async (command: string, args: Record<string, unknown> = {}) => {
            if (command !== "gui_clear_local_data_and_restart") throw new Error(command);
            localStorage.setItem("cleanup-arguments", JSON.stringify(args));
            throw "busy";
        } } });
    });
    await trigger.click();
    await dialog.getByRole("button", { name: "Delete and restart" }).click();
    await expect(dialog.getByRole("alert")).toContainText("Close other clients");
    expect(await page.evaluate(() => JSON.parse(localStorage.getItem("cleanup-arguments") ?? "null"))).toEqual({
        failureMessage: "Some data may already be deleted. Check file access and try again.",
    });
});

test("Settings can restart setup with confirmation and retry, then saves real progress again", async ({ page }) => {
    const saved: OnboardingProgress = {
        completed: ["appearance", "import", "unityHub", "directories", "finish"], purpose: "general", pendingInstall: null,
    };
    await page.goto("/browser-harness.html");
    await page.evaluate((progress) => localStorage.setItem("fixture-onboarding", JSON.stringify(progress)), saved);
    await page.goto(`${fixture}reset-fails&route=/settings`);
    const review = page.getByRole("button", { name: "Review setup guide", exact: true });
    await review.click();
    const dialog = dialogWithHeading(page, "Restart setup?");
    const cancel = dialog.getByRole("button", { name: "Cancel", exact: true });
    await expect(cancel).toBeFocused();
    await cancel.click();
    await expect(review).toBeFocused();
    const readProgress = () => page.evaluate(() => localStorage.getItem("fixture-onboarding"));
    expect(await readProgress()).toBe(JSON.stringify(saved));

    await review.click();
    const restart = dialog.getByRole("button", { name: "Restart setup", exact: true });
    await restart.click();
    await expect(dialog.getByRole("alert")).toHaveText("Could not reset setup progress. Try again.");
    expect(await readProgress()).toBe(JSON.stringify(saved));
    await restart.click();
    await expect(heading(page, "Welcome to ALCOMD")).toBeFocused();
    expect(await readProgress()).toBeNull();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);

    await next(page);
    await page.goto(`${fixture}fresh`);
    await expect(heading(page, "What will you use ALCOMD for?")).toBeFocused();
});

test("the sidebar opens steps directly and still requests a purpose when continuing configuration", async ({ page }) => {
    await page.goto(`${fixture}fresh`);
    const progress = page.getByRole("list", { name: "Setup progress" });
    const folders = progress.getByRole("button", { name: "Project and backup folders", exact: true });
    await folders.focus();
    await page.keyboard.press("Enter");
    await expect(heading(page, "Project and backup folders")).toBeFocused();
    await expect(progress.locator('[aria-current="step"]')).toHaveText(/Project and backup folders/);
    expect(await page.evaluate(() => localStorage.getItem("fixture-onboarding"))).toBeNull();

    await next(page);
    await expect(heading(page, "What will you use ALCOMD for?")).toBeFocused();
    await page.getByRole("radio", { name: "General projects" }).click();
    await progress.getByRole("button", { name: "Unity Hub", exact: true }).click();
    await expect(heading(page, "Unity Hub")).toBeFocused();
    expect(await page.evaluate(() => JSON.parse(localStorage.getItem("fixture-onboarding")!))).toEqual({
        completed: [], purpose: "general", pendingInstall: null,
    });

    await page.goto(`${fixture}fresh`);
    await expect(heading(page, "Welcome to ALCOMD")).toBeFocused();
    await page.setViewportSize({ width: 320, height: 440 });
    await folders.click();
    await page.getByRole("button", { name: "Skip setup", exact: true }).click();
    await expect(heading(page, "Get started with ALCOMD")).toBeFocused();
    await finishSetup(page);
    await expect(page).toHaveURL(/\/projects$/);
    expect(await requests(page, "extensions.inspectSource")).toHaveLength(0);
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
});

test("the sidebar end page entry switches from Skip setup to Get started without completing setup", async ({ page }) => {
    await page.goto(`${fixture}fresh`);
    const progress = page.getByRole("list", { name: "Setup progress" });
    const sidebar = page.getByRole("complementary");
    const skip = sidebar.getByRole("button", { name: "Skip setup", exact: true });
    const getStarted = sidebar.getByRole("button", { name: "Get started", exact: true });
    await expect(skip).toBeEnabled();
    await expect(progress.getByRole("listitem")).toHaveCount(5);
    const folders = progress.getByRole("button", { name: "Project and backup folders", exact: true });
    const foldersBox = (await folders.boundingBox())!;
    const skipBox = (await skip.boundingBox())!;
    const sidebarBox = (await sidebar.boundingBox())!;
    expect(skipBox.x).toBe(foldersBox.x);
    expect(skipBox.width).toBe(foldersBox.width);
    expect(skipBox.y).toBeGreaterThan(foldersBox.y + foldersBox.height);
    const skipRow = (await sidebar.locator(".onboarding-sidebar-footer").boundingBox())!;
    const sidebarBottomPadding = await sidebar.evaluate((element) => Number.parseFloat(getComputedStyle(element).paddingBlockEnd));
    expect(sidebarBox.y + sidebarBox.height - skipRow.y - skipRow.height).toBeCloseTo(sidebarBottomPadding);
    const main = page.getByRole("main");
    const pageBeforeSkip = await main.boundingBox();
    await skip.click();
    await expect(main.getByRole("heading", { name: "Get started with ALCOMD", level: 1 })).toBeFocused();
    await expect(progress.getByRole("listitem")).toHaveCount(5);
    await expect(skip).toHaveCount(0);
    await expect(getStarted).toBeEnabled();
    await expect(sidebar.locator('[aria-current="step"]')).toHaveText("Get started");
    expect(await getStarted.boundingBox()).toEqual(skipBox);
    expect(await sidebar.boundingBox()).toEqual(sidebarBox);
    expect(await main.boundingBox()).toEqual(pageBeforeSkip);
    await folders.click();
    await expect(heading(page, "Project and backup folders")).toBeFocused();
    await expect(getStarted).toHaveCount(0);
    await skip.click();
    await expect(heading(page, "Get started with ALCOMD")).toBeFocused();
    await getStarted.click();
    await expect(heading(page, "Get started with ALCOMD")).toBeVisible();
    expect(await page.evaluate(() => localStorage.getItem("fixture-onboarding"))).toBeNull();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);

    await finishSetup(page);
    await expect(heading(page, "Projects")).toBeVisible();
    expect(await page.evaluate(() => JSON.parse(localStorage.getItem("fixture-onboarding")!))).toEqual({
        completed: ["finish"], purpose: null, pendingInstall: null,
    });
    await page.goto(`${fixture}fresh`);
    await expect(heading(page, "Projects")).toBeVisible();
});

for (const [locale, welcome, use, back, forward, skip, started, endTitle, finish] of [
    ["zh-CN", "欢迎使用 ALCOMD", "你打算用 ALCOMD 做什么？", "上一步", "下一步", "跳过引导", "开始使用", "开始使用 ALCOMD", "完成"],
    ["ja-JP", "ALCOMD へようこそ", "ALCOMD を何に使いますか？", "前へ", "次へ", "スキップ", "はじめに", "ALCOMD を使い始める", "完了"]
] as const) {
    test(`translates first-run headings and controls in ${locale}`, async ({ page }) => {
        await page.goto(`${fixture}fresh&locale=${locale}`);
        await expect(heading(page, welcome)).toBeVisible();
        await expect(page.getByRole("button", { name: back, exact: true })).toBeDisabled();
        await page.getByRole("button", { name: forward, exact: true }).click();
        await expect(heading(page, use)).toBeFocused();
        await expect(page.locator("html")).toHaveAttribute("lang", locale);
        await page.getByRole("button", { name: skip, exact: true }).click();
        await expect(heading(page, endTitle)).toBeFocused();
        await expect(page.getByRole("complementary").getByRole("button", { name: started, exact: true })).toBeEnabled();
        await page.getByRole("main").getByRole("button", { name: finish, exact: true }).click();
        await expect(page).toHaveURL(/\/projects$/);
    });
}

test("Next installs and enables the stable VRChat extension from the purpose page", async ({ page }) => {
    await chooseVrchat(page);
    await next(page);
    const progress = page.getByRole("progressbar", { name: "Setting up VRChat Resources…" });
    await expect(progress).toBeVisible();
    await expect(progress).toHaveAttribute("aria-valuenow", "5");
    await expect(progress).toHaveAttribute("aria-valuemax", "100");
    await expect(heading(page, "What will you use ALCOMD for?")).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect.poll(() => requests(page, "extensions.applyInstall")).toHaveLength(1);
    expect((await requests(page, "extensions.planInstallFromSource"))[0]?.params.version).toBe("1.10.0");
    expect((await requests(page, "extensions.planInstallFromSource"))[0]?.params).toMatchObject({ enable: true, onboarding: true });
    expect(await requests(page, "extensions.enable")).toHaveLength(0);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await expect(heading(page, "Import existing data")).toBeFocused();
    expect(await requests(page, "extensions.enable")).toHaveLength(0);
    await next(page);
    await expect(heading(page, "Unity Hub")).toBeFocused();
});

for (const [mode, options, review] of [
    ["fresh", "&h4-terms", "installation terms"],
    ["fresh", "&onboarding-native", "native backend"],
    ["disabled", "&onboarding-native", "installed native backend"],
] as const) {
    test(`VRChat setup leaves ${review} to Extensions`, async ({ page }) => {
        await chooseVrchat(page, mode, options);
        await next(page);
        await expect(page.getByRole("alert")).toHaveText("VRChat Resources needs to be reviewed in Extensions.");
        await expect(page.getByRole("dialog")).toHaveCount(0);
        expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
        expect(await requests(page, "extensions.enable")).toHaveLength(0);
        await page.getByRole("button", { name: "Continue without VRChat Resources" }).click();
        await expect(heading(page, "Import existing data")).toBeFocused();
    });
}

for (const mode of ["wrong-source", "fresh"] as const) {
    test(`VRChat setup can continue when the source is ${mode === "wrong-source" ? "mismatched" : "offline"}`, async ({ page }) => {
        await chooseVrchat(page, mode);
        if (mode === "fresh") await page.evaluate(() => window.h4Management.failNext("extensions.inspectSource", "extension_source_unavailable"));
        await next(page);
        await expect(page.getByRole("alert")).toBeVisible();
        await page.getByRole("button", { name: "Continue without VRChat Resources" }).click();
        await expect(heading(page, "Import existing data")).toBeFocused();
        expect(await requests(page, "extensions.planInstallFromSource")).toHaveLength(0);
        expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    });
}

for (const mode of ["enabled", "disabled"] as const) {
    test(`uses the existing ${mode} VRChat Resources installation`, async ({ page }) => {
        await chooseVrchat(page, mode);
        await next(page);
        await expect(heading(page, "Import existing data")).toBeFocused();
        expect(await requests(page, "extensions.inspectSource")).toHaveLength(0);
        expect(await requests(page, "extensions.enable")).toHaveLength(mode === "enabled" ? 0 : 1);
    });
}

test("reopening follows the accepted VRChat installation without submitting it again", async ({ page }) => {
    await seed(page, { completed: ["appearance"], purpose: "vrchat", pendingInstall: {
        planId: "00000000-0000-4000-8000-000000000801", planFingerprint: "a".repeat(64),
        operationId: ONBOARDING_OPERATION
    } });
    await page.goto(`${fixture}running`);
    await expect(heading(page, "What will you use ALCOMD for?")).toBeFocused();
    await expect(page.getByRole("radio", { name: "VRChat projects" })).toHaveJSProperty("checked", true);
    await next(page);
    await expect.poll(() => requests(page, "operations.get").then((calls) => calls.map((call) => call.params.operationId)))
        .toContain(ONBOARDING_OPERATION);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await expect(heading(page, "Import existing data")).toBeFocused();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    expect(await requests(page, "extensions.enable")).toHaveLength(1);
});

test("retry after a lost install response keeps the same request through reconnect failures", async ({ page }) => {
    await chooseVrchat(page);
    await page.evaluate(() => window.h4Management.failNext("extensions.applyInstall", "write_outcome_unknown"));
    await next(page);
    await expect(page.getByRole("alert")).toBeVisible();
    const savedAttempt = () => page.evaluate(() =>
        (JSON.parse(localStorage.getItem("fixture-onboarding")!) as OnboardingProgress).pendingInstall);
    const original = await savedAttempt();
    expect(original).toEqual({ planId: expect.any(String), planFingerprint: "a".repeat(64), operationId: null });
    const operationId = await page.evaluate(() => window.h4Management.lastOperationId);
    expect(operationId).toEqual(expect.any(String));
    for (const code of ["daemon_unavailable", "daemon_start_timeout"]) {
        await page.evaluate((failure) => window.h4Management.failNext("extensions.applyInstall", failure), code);
        await next(page);
        await expect(page.getByRole("alert")).toHaveText("The write result is unknown. Retry with the same details to recover the original request.");
        expect(await savedAttempt()).toEqual(original);
    }
    await next(page);
    await expect.poll(savedAttempt).toEqual({ ...original, operationId });
    const calls = await requests(page, "extensions.applyInstall");
    expect(calls).toHaveLength(4);
    expect(calls.map((call) => call.params)).toEqual(Array(4).fill(calls[0]?.params));
    expect(await requests(page, "extensions.planInstallFromSource")).toHaveLength(1);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await expect(heading(page, "Import existing data")).toBeFocused();
    await expect.poll(savedAttempt).toBeNull();
});
