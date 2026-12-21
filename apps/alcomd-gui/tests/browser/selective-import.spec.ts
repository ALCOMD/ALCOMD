import { expect, test, type Page } from "@playwright/test";
import { createTranslator } from "../../src/i18n";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const folder = (page: Page) => button(page, "Choose source data folder");
const preview = (page: Page) => button(page, "Preview import");
const apply = (page: Page) => button(page, "Import selected category");
const calls = (page: Page) => page.evaluate(() => window.resourceRequests.filter((r) => r.method.startsWith("import.")));

async function openImport(page: Page, mode = "ready") {
    await page.addInitScript(() => localStorage.setItem("fixture-onboarding", JSON.stringify({
        completed: ["appearance"], purpose: "general", pendingInstall: null,
    })));
    await page.goto("/browser-harness.html?onboarding-fixture=fresh&import-fixture=" + mode);
    await expect(page.getByRole("heading", { name: "Import existing data" })).toHaveCount(1);
    await expect(folder(page)).toBeVisible();
}

async function choose(page: Page, field: string, value: string) {
    await page.getByRole("combobox", { name: field }).click();
    await page.getByRole("option", { name: value, exact: true }).click();
}

test("onboarding confirms only the reviewed request and preserves the original folder spelling", async ({ page }) => {
    await openImport(page, "ready&hold-preview&hold-apply&cancel-directory");
    await expect(preview(page)).toBeDisabled();
    await folder(page).click();
    const path = "C:\\Fixture\\" + "Example".repeat(15) + "\\Data";
    await expect(page.getByText(path, { exact: true })).toHaveAttribute("title", path);
    await preview(page).click();
    await expect(button(page, "Reading source data…")).toBeDisabled();
    await expect(button(page, "Next")).toBeDisabled();
    await expect(folder(page)).toBeDisabled();
    await page.evaluate(() => window.dispatchEvent(new Event("test-preview-ready")));
    await expect(apply(page)).toBeEnabled();
    await folder(page).click();
    await expect(apply(page)).toBeEnabled();
    expect(await calls(page)).toHaveLength(1);
    await apply(page).click();
    await expect(button(page, "Importing…")).toBeDisabled();
    await expect(button(page, "Previous")).toBeDisabled();
    await page.evaluate(() => window.dispatchEvent(new Event("test-apply-ready")));
    await expect(page.getByText("Import completed.")).toBeVisible();
    await expect(page.getByText("Existing projects kept unchanged").locator("..")).toHaveText("Existing projects kept unchanged1");
    await expect(apply(page)).toHaveCount(0);
    await expect(button(page, "Next")).toBeEnabled();
    const params = { sourceRoot: "\\\\?\\" + path, source: "alcomd3", category: "projects" };
    expect(await calls(page)).toEqual([
        { method: "import.preview", params },
        { method: "import.apply", params: { ...params, planDigest: "1".padStart(64, "0") } },
    ]);
    await choose(page, "Import category", "Templates");
    await expect(page.getByText("Import completed.")).toHaveCount(0);
});

test("a stale resources preview cannot be confirmed twice and the next preview uses a new digest", async ({ page }) => {
    await openImport(page, "stale");
    await choose(page, "Source application", "VCC");
    await expect(page.getByText("Choose the VRChatCreatorCompanion data folder.")).toBeVisible();
    await folder(page).click();
    await preview(page).click();
    await expect(apply(page)).toBeVisible();
    await choose(page, "Import category", "Repositories and local packages");
    await expect(apply(page)).toHaveCount(0);
    await preview(page).click();
    await apply(page).click();
    await expect(page.getByRole("alert")).toContainText("Completed steps are kept");
    await expect(page.getByText(/private apply detail/)).toHaveCount(0);
    await expect(apply(page)).toHaveCount(0);
    await preview(page).click();
    await apply(page).click();
    await expect(page.getByText("Local packages confirmed")).toBeVisible();
    expect((await calls(page)).filter((request) => request.method === "import.apply").map((r) => r.params)).toEqual(
        ["2", "3"].map((digest) => expect.objectContaining({ source: "vcc", category: "resources", planDigest: digest.padStart(64, "0") })),
    );
});

test("an empty template selection offers no write and the user can continue setup", async ({ page }) => {
    await openImport(page, "empty");
    await folder(page).click();
    await choose(page, "Import category", "Templates");
    await preview(page).click();
    await expect(page.getByText(/Nothing to import/)).toBeVisible();
    await expect(page.getByText("Templates needing review")).toBeVisible();
    await expect(apply(page)).toHaveCount(0);
    await button(page, "Next").click();
    await expect(page.getByRole("heading", { name: "Unity Hub", level: 1 })).toBeVisible();
    expect(await calls(page)).toHaveLength(1);
});

for (const locale of ["zh-CN", "ja-JP"] as const) {
    test("About displays localized preference reviews and results at narrow widths " + locale, async ({ page }, testInfo) => {
        const t = createTranslator(locale);
        await page.setViewportSize({ width: 720, height: 560 });
        await page.goto("/browser-harness.html?route=%2Fabout&state=ready&import-fixture=ready&locale=" + locale);
        const section = page.getByRole("region", { name: t("Import existing data") });
        await expect(section).toBeVisible();
        await choose(page, t("Source application"), "ALCOMD3 2.1.0 Beta");
        await button(page, t("Choose source data folder")).click();
        await button(page, t("Preview import")).click();
        const status = section.getByRole("status");
        for (const group of ["Language", "Project and backup folders", "VCC links"]) {
            await expect(status).toContainText(t(group));
        }
        expect(await section.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
        await expect(button(page, t("Import selected category"))).toBeInViewport({ ratio: 1 });
        await page.screenshot({ path: testInfo.outputPath("review.png") });
        await button(page, t("Import selected category")).click();
        await expect(status).toContainText(t("Your preferences were updated."));
        await choose(page, t("Import category"), t("Theme"));
        await button(page, t("Preview import")).click();
        await expect(status).toContainText(t("Dark"));
        await button(page, t("Import selected category")).click();
        await expect(status).toContainText(t("Your preferences already matched the source."));
    });
}

test("a keyboard user can reach the import confirmation in a small onboarding window", async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 800, height: 560 });
    await openImport(page);
    await folder(page).click();
    await preview(page).focus();
    await page.keyboard.press("Enter");
    await expect(apply(page)).toBeEnabled();
    await expect(apply(page)).toBeInViewport({ ratio: 1 });
    await expect(button(page, "Skip import")).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("keyboard.png") });
    await page.keyboard.press("Tab");
    await expect(apply(page)).toBeFocused();
    await expect(apply(page)).toBeInViewport();
    await page.keyboard.press("Enter");
    await expect(page.getByText("Import completed.")).toBeInViewport();
    await expect(button(page, "Next")).toBeVisible();
});

test("skipping the reviewed category continues onboarding without a write", async ({ page }) => {
    await openImport(page);
    await folder(page).click();
    await preview(page).click();
    await button(page, "Skip import").click();
    await expect(page.getByRole("heading", { name: "Unity Hub", level: 1 })).toBeVisible();
    await expect(button(page, "Next")).toBeEnabled();
    expect(await calls(page)).toHaveLength(1);
});

for (const mode of ["language", "reload-error"]) {
    test("settings receipt survives the post-import read " + mode, async ({ page }) => {
        await openImport(page, mode);
        await choose(page, "Source application", "ALCOMD3 2.1.0 Beta");
        await folder(page).click();
        await preview(page).click();
        await apply(page).click();
        if (mode === "language") {
            await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
            await expect(page.getByText("导入完成。", { exact: true })).toBeVisible();
        } else {
            await expect(page.getByText("Import completed.")).toBeVisible();
            await expect(page.getByText(/Could not reload your preferences/)).toBeVisible();
            await expect(apply(page)).toHaveCount(0);
        }
        expect((await calls(page)).filter((entry) => entry.method === "import.apply")).toHaveLength(1);
    });
}

for (const [mode, message] of [
    ["ready&picker-error", "Could not open the folder picker"],
    ["unreadable", "Could not read this category"],
    ["wrong-receipt", "The write result is unknown"],
    ["missing-package", "The user package folder is unavailable"],
] as const) {
    test("safe import feedback for " + mode, async ({ page }) => {
        await openImport(page, mode);
        if (mode === "missing-package") await choose(page, "Import category", "Repositories and local packages");
        await folder(page).click();
        if (!mode.includes("picker-error")) await preview(page).click();
        if (mode === "wrong-receipt" || mode === "missing-package") await apply(page).click();
        await expect(page.getByRole("alert")).toContainText(message);
        await expect(page.getByText(/private |Import completed/)).toHaveCount(0);
        await expect(apply(page)).toHaveCount(0);
        await expect(button(page, "Next")).toBeEnabled();
    });
}
