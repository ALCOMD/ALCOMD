import { expect, test, type Page } from "@playwright/test";
import type { OnboardingProgress } from "../../src/onboarding-progress";
import { ONBOARDING_OPERATION, ONBOARDING_VRCHAT } from "./h4-management-client";

const fixture = "/browser-harness.html?onboarding-fixture=";
const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const next = (page: Page) => page.getByRole("button", { name: "Continue", exact: true }).click();
const dialogWithHeading = (page: Page, name: string) => page.locator("md-dialog").filter({ has: page.locator("[slot=headline]").filter({ hasText: name }) });
const requests = (page: Page, method: string) => page.evaluate((name) =>
    window.h4Management.requests.filter((request) => request.method === name), method);

async function seed(page: Page, progress: OnboardingProgress) {
    await page.addInitScript((saved) => {
        if (localStorage.getItem("fixture-onboarding") === null) localStorage.setItem("fixture-onboarding", JSON.stringify(saved));
    }, progress);
}

async function reachVrchat(page: Page, mode = "fresh", extra = "") {
    await page.goto(`${fixture}${mode}${extra}`);
    await expect(heading(page, "Welcome to ALCOMD")).toBeVisible();
    await next(page);
    await page.getByRole("radio", { name: "VRChat projects" }).click();
    await next(page);
    await expect(heading(page, "VRChat Resources")).toBeVisible();
}

async function startReview(page: Page) {
    await page.getByRole("button", { name: "Install VRChat Resources" }).click();
    const dialog = dialogWithHeading(page, "Install VRChat Resources");
    await dialog.getByRole("button", { name: "Continue", exact: true }).click();
    return dialog;
}

test("general setup resumes its saved steps and leaves the desktop link queued until projects open", async ({ page }) => {
    const url = `${fixture}fresh&desktop-link-fixture=repository`;
    await page.goto(url);
    await expect(heading(page, "Welcome to ALCOMD")).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await next(page);
    await page.getByRole("radio", { name: "General projects" }).click();
    await next(page);
    await expect(heading(page, "Import existing data")).toBeVisible();
    await next(page);
    await expect(heading(page, "Unity Hub")).toBeVisible();
    await page.goto(url);
    await expect(heading(page, "Unity Hub")).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.getByRole("button", { name: "Back", exact: true }).click();
    await expect(heading(page, "Import existing data")).toBeVisible();
    await next(page);
    await next(page);
    await expect(heading(page, "Project and backup folders")).toBeVisible();
    await page.getByRole("button", { name: "Enter projects" }).click();
    await expect(page).toHaveURL(/\/projects$/);
    await expect(dialogWithHeading(page, "Add repository")).toBeVisible();
    expect(await requests(page, "extensions.inspectSource")).toHaveLength(0);
    await page.goto(`${fixture}fresh`);
    await expect(heading(page, "Welcome to ALCOMD")).toHaveCount(0);
    await expect.poll(() => requests(page, "projects.list").then((calls) => calls.length)).toBeGreaterThan(0);
    const saved = await page.evaluate(() => localStorage.getItem("fixture-onboarding"));
    const preview = page.getByRole("button", { name: "Preview first-run setup (dev)" });
    await preview.click();
    await expect(heading(page, "Welcome to ALCOMD")).toBeVisible();
    await next(page);
    await page.getByRole("button", { name: "Exit setup preview" }).click();
    await expect(preview).toBeVisible();
    expect(await page.evaluate(() => localStorage.getItem("fixture-onboarding"))).toBe(saved);
});

for (const [locale, welcome, use, forward] of [
    ["zh-CN", "欢迎使用 ALCOMD", "你打算用 ALCOMD 做什么？", "继续"],
    ["ja-JP", "ALCOMD へようこそ", "ALCOMD を何に使いますか？", "続行"]
] as const) {
    test(`translates first-run headings and controls in ${locale}`, async ({ page }) => {
        await page.goto(`${fixture}fresh&locale=${locale}`);
        await expect(heading(page, welcome)).toBeVisible();
        await page.getByRole("button", { name: forward, exact: true }).click();
        await expect(heading(page, use)).toBeFocused();
        await expect(page.locator("html")).toHaveAttribute("lang", locale);
    });
}

test("VRChat installation requires resource and permission review, then an explicit enable action", async ({ page }) => {
    await reachVrchat(page, "fresh", "&h4-terms");
    expect(await requests(page, "extensions.inspectSource")).toHaveLength(0);
    const dialog = await startReview(page);
    await dialog.getByRole("button", { name: "Install extension", exact: true }).click();
    await expect(dialog.getByRole("heading", { name: "Extension terms" })).toBeVisible();
    await expect(dialog.getByText("VRChat Official", { exact: true })).toBeVisible();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    await dialog.getByRole("button", { name: "Agree and continue" }).click();
    await expect(dialog.getByRole("heading", { name: "Required permissions" })).toBeVisible();
    await dialog.getByRole("button", { name: "Agree and install" }).click();
    await expect(dialog).toHaveCount(0);
    expect((await requests(page, "extensions.planInstallFromSource"))[0]?.params.version).toBe("1.10.0");
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(1);
    expect(await requests(page, "extensions.enable")).toHaveLength(0);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await page.getByRole("button", { name: "Enable", exact: true }).click();
    await expect(page.getByText("VRChat Resources is ready.")).toBeVisible();
    expect((await requests(page, "extensions.enable"))[0]?.params.extensionId).toBe(ONBOARDING_VRCHAT);
    await next(page);
    await next(page);
    await expect(heading(page, "Unity Hub")).toBeVisible();
});

test("declining an install leaves VRChat Resources untouched and permits deferred setup", async ({ page }) => {
    await reachVrchat(page);
    const dialog = await startReview(page);
    await dialog.getByRole("button", { name: "Install extension", exact: true }).click();
    await dialog.getByRole("button", { name: "Decline" }).click();
    await expect(dialog.getByRole("status").getByText(/declined/)).toBeVisible();
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Install later" }).click();
    await expect(heading(page, "Import existing data")).toBeVisible();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    expect(await requests(page, "extensions.enable")).toHaveLength(0);
});

for (const mode of ["wrong-source", "fresh"] as const) {
    test(`VRChat setup skips a ${mode === "wrong-source" ? "mismatched" : "temporarily unavailable"} source without applying a plan`, async ({ page }) => {
        await reachVrchat(page, mode);
        if (mode === "fresh") await page.evaluate(() => window.h4Management.failNext("extensions.inspectSource", "extension_source_unavailable"));
        const dialog = await startReview(page);
        await expect(dialog.locator("[data-notification-error]")).toBeVisible();
        await page.keyboard.press("Escape");
        await page.getByRole("button", { name: "Enter projects" }).click();
        await expect(page).toHaveURL(/\/projects$/);
        expect(await requests(page, "extensions.planInstallFromSource")).toHaveLength(0);
        expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    });
}

for (const mode of ["enabled", "disabled"] as const) {
    test(`detects the existing ${mode} VRChat Resources installation`, async ({ page }) => {
        await reachVrchat(page, mode);
        if (mode === "disabled") await page.getByRole("button", { name: "Enable", exact: true }).click();
        await expect(page.getByText("VRChat Resources is ready.")).toBeVisible();
        expect(await requests(page, "extensions.inspectSource")).toHaveLength(0);
        expect(await requests(page, "extensions.enable")).toHaveLength(mode === "enabled" ? 0 : 1);
    });
}

test("reopening follows the accepted VRChat installation without submitting it again", async ({ page }) => {
    await seed(page, { completed: ["appearance"], purpose: "vrchat", pendingInstall: {
        planId: "00000000-0000-4000-8000-000000000801", planFingerprint: "a".repeat(64),
        installationTermsAccepted: false, requiredPermissionsAccepted: true, operationId: ONBOARDING_OPERATION
    } });
    await page.goto(`${fixture}running`);
    await expect(heading(page, "VRChat Resources")).toBeVisible();
    await expect.poll(() => requests(page, "operations.get").then((calls) => calls.map((call) => call.params.operationId)))
        .toContain(ONBOARDING_OPERATION);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await expect(page.getByRole("button", { name: "Enable", exact: true })).toBeVisible();
    expect(await requests(page, "extensions.applyInstall")).toHaveLength(0);
    expect(await requests(page, "extensions.enable")).toHaveLength(0);
});

test("retry after a lost install response keeps the same request through reconnect failures", async ({ page }) => {
    await reachVrchat(page, "fresh", "&h4-terms");
    const dialog = await startReview(page);
    await dialog.getByRole("button", { name: "Install extension", exact: true }).click();
    await dialog.getByRole("button", { name: "Agree and continue" }).click();
    await page.evaluate(() => window.h4Management.failNext("extensions.applyInstall", "write_outcome_unknown"));
    await dialog.getByRole("button", { name: "Agree and install" }).click();
    await expect(dialog.getByText("The result of this request is unknown.")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    const savedAttempt = () => page.evaluate(() =>
        (JSON.parse(localStorage.getItem("fixture-onboarding")!) as OnboardingProgress).pendingInstall);
    const original = await savedAttempt();
    expect(original).toMatchObject({ operationId: null, installationTermsAccepted: true, requiredPermissionsAccepted: true });
    const operationId = await page.evaluate(() => window.h4Management.lastOperationId);
    expect(operationId).toEqual(expect.any(String));
    for (const code of ["daemon_unavailable", "daemon_start_timeout"]) {
        await expect(page.getByText("A reviewed installation is pending.", { exact: false })).toBeVisible();
        await page.evaluate((failure) => window.h4Management.failNext("extensions.applyInstall", failure), code);
        await page.getByRole("button", { name: "Retry", exact: true }).click();
        await expect(page.getByRole("alert")).toHaveText("The write result is unknown. Retry with the same details to recover the original request.");
        expect(await savedAttempt()).toEqual(original);
    }
    await expect(page.getByText("A reviewed installation is pending.", { exact: false })).toBeVisible();
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    await expect.poll(savedAttempt).toEqual({ ...original, operationId });
    const calls = await requests(page, "extensions.applyInstall");
    expect(calls).toHaveLength(4);
    expect(calls.map((call) => call.params)).toEqual(Array(4).fill(calls[0]?.params));
    expect(await requests(page, "extensions.planInstallFromSource")).toHaveLength(1);
    await page.evaluate(() => window.h4Management.complete("succeeded"));
    await expect(page.getByRole("button", { name: "Enable", exact: true })).toBeVisible();
    await expect.poll(savedAttempt).toBeNull();
});
