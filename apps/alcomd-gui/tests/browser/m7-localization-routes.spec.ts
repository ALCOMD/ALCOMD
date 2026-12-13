import { selectSettingsSection } from "./settings-sections";
import { expect, test, type Page } from "@playwright/test";
import { createTranslator } from "../../src/i18n";
import { requestErrorMessage } from "../../src/request-errors";

type RouteExpectation = {
    path: string;
    title: string;
    role: "button" | "columnheader" | "searchbox" | "heading";
    control: string;
};

const languages = [
    {
        locale: "zh-CN", name: "简体中文", settings: "设置", otherName: "日本語", otherLocale: "ja-JP",
        routes: [
            { path: "/resources/repositories", title: "资源", role: "button", control: "添加存储库" },
            { path: "/resources/user-packages", title: "资源", role: "button", control: "添加文件夹" },
            { path: "/resources/templates", title: "资源", role: "button", control: "创建模板" },
            { path: "/settings", title: "设置", role: "button", control: "手动选择" },
            { path: "/extensions", title: "扩展", role: "button", control: "安装扩展" },
            { path: "/operations", title: "任务", role: "heading", control: "暂无任务" },
            { path: "/about", title: "关于", role: "heading", control: "许可证" }
        ]
    },
    {
        locale: "ja-JP", name: "日本語", settings: "設定", otherName: "简体中文", otherLocale: "zh-CN",
        routes: [
            { path: "/resources/repositories", title: "パッケージ&テンプレート", role: "button", control: "リポジトリを追加" },
            { path: "/resources/user-packages", title: "パッケージ&テンプレート", role: "button", control: "フォルダーを登録" },
            { path: "/resources/templates", title: "パッケージ&テンプレート", role: "button", control: "テンプレートを作成" },
            { path: "/settings", title: "設定", role: "button", control: "手動で選択" },
            { path: "/extensions", title: "拡張機能", role: "button", control: "拡張機能をインストール" },
            { path: "/operations", title: "タスク", role: "heading", control: "タスクはまだありません" },
            { path: "/about", title: "このアプリについて", role: "heading", control: "ライセンス" }
        ]
    }
] satisfies Array<{
    locale: string;
    name: string;
    settings: string;
    otherName: string;
    otherLocale: string;
    routes: RouteExpectation[];
}>;

const englishRoutes: RouteExpectation[] = [
    { path: "/resources/repositories", title: "Resources", role: "button", control: "Add repository" },
    { path: "/resources/user-packages", title: "Resources", role: "button", control: "Enroll folder" },
    { path: "/resources/templates", title: "Resources", role: "button", control: "Create template" },
    { path: "/settings", title: "Settings", role: "button", control: "Manually select" },
    { path: "/extensions", title: "Extensions", role: "button", control: "Install extension" },
    { path: "/operations", title: "Tasks", role: "heading", control: "No operations yet" },
    { path: "/about", title: "About", role: "heading", control: "Licenses" }
];

test("Shared Select refreshes translated selected text without changing value, focus or settings", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fsettings&theme-save=hold");
    await selectSettingsSection(page, "appearance");
    const motion = page.locator("#settings-motion");
    await expect(motion).toHaveJSProperty("value", "system");
    await expect(motion.getByRole("combobox")).toContainText("System");
    const observed = await motion.evaluateHandle((element) => {
        const events: string[] = [];
        element.addEventListener("input", () => events.push("input"));
        element.addEventListener("change", () => events.push("change"));
        return { element, events };
    });
    for (const [index, language] of [
        { name: "简体中文", locale: "zh-CN", selected: "跟随系统", options: ["跟随系统", "启用动画", "关闭动画"] },
        { name: "English", locale: "en-US", selected: "System", options: ["System", "Enable animations", "Disable animations"] }
    ].entries()) {
        const locale = page.locator("#settings-locale");
        const lifecycle = await locale.evaluateHandle((element) => ({
            opened: new Promise<void>((resolve) => element.addEventListener("opened", () => resolve(), { once: true })),
            closed: new Promise<void>((resolve) => element.addEventListener("closed", () => resolve(), { once: true }))
        }));
        await locale.getByRole("combobox").click();
        await lifecycle.evaluate((events) => events.opened);
        await page.getByRole("option", { name: language.name, exact: true }).click();
        await lifecycle.evaluate((events) => events.closed);
        await lifecycle.dispose();
        await expect.poll(() => page.evaluate(() => window.settingsRequests.length)).toBe(index + 1);
        await motion.getByRole("combobox").focus();
        await expect(motion.getByRole("combobox")).toBeFocused();
        await page.evaluate(() => window.dispatchEvent(new Event("test-theme-save-ready")));
        await expect(page.locator("html")).toHaveAttribute("lang", language.locale);
        await expect(motion.locator("md-select-option")).toHaveText(language.options);
        await expect(motion.getByRole("combobox")).toContainText(language.selected);
        await expect(motion.getByRole("combobox")).toBeFocused();
        await expect(motion).toHaveJSProperty("value", "system");
        await expect(motion).toHaveJSProperty("disabled", false);
        expect(await motion.evaluate((element, state) => element === state.element, observed)).toBe(true);
        expect(await observed.evaluate((state) => state.events)).toEqual([]);
        expect(await page.evaluate(() => window.settingsWrites)).toHaveLength(index + 1);
    }
    await observed.dispose();
    expect(await page.evaluate(() => window.settingsRequests.map((request) => request.update))).toEqual([{ locale: "zh-CN" }, { locale: "en-US" }]);
    expect(await page.evaluate(() => window.settingsWrites)).toEqual([{ expectedRevision: 7, revision: 8 }, { expectedRevision: 8, revision: 9 }]);
    expect(await page.evaluate(() => window.packageRequests)).toEqual([]);
});

for (const language of languages) {
    test(`${language.locale} covers the existing utility routes and switches back to English without translating external data`, async ({ page }) => {
        test.setTimeout(60_000);
        await page.goto("/browser-harness.html?route=%2Fsettings&state=package-user-source");
        await expect(page.getByRole("heading", { level: 1, name: "Settings", exact: true })).toBeVisible();
        await saveLanguage(page, language.name, language.locale);
        await expect(page.locator("html")).toHaveAttribute("lang", language.locale);
        await expect(page.getByRole("heading", { level: 1, name: language.settings, exact: true })).toBeVisible();

        for (const route of language.routes) {
            await visitFixtureRoute(page, route.path);
            if (route.path === "/settings") await selectSettingsSection(page, "associations");
            await expect(page.getByRole("heading", { level: 1, name: route.title, exact: true })).toBeVisible();
            await expect(page.getByRole(route.role, { name: route.control, exact: true })).toBeVisible();
            await expect(page.locator("html")).toHaveAttribute("lang", language.locale);
            await assertExternalFixtureText(page, route.path);
        }

        // Exercise both saved non-English preferences before restoring English. These
        // are the only settings mutations; visits must not create additional writes.
        await visitFixtureRoute(page, "/settings");
        await saveLanguage(page, language.otherName, language.otherLocale);
        await expect(page.locator("html")).toHaveAttribute("lang", language.otherLocale);
        await saveLanguage(page, "English", "en-US");
        await expect(page.locator("html")).toHaveAttribute("lang", "en-US");
        await expect(page.getByRole("heading", { level: 1, name: "Settings", exact: true })).toBeVisible();

        for (const route of englishRoutes) {
            await visitFixtureRoute(page, route.path);
            if (route.path === "/settings") await selectSettingsSection(page, "associations");
            await expect(page.getByRole("heading", { level: 1, name: route.title, exact: true })).toBeVisible();
            await expect(page.getByRole(route.role, { name: route.control, exact: true })).toBeVisible();
            await assertExternalFixtureText(page, route.path);
        }
        expect(await page.evaluate(() => window.settingsWrites)).toEqual([
            { expectedRevision: 7, revision: 8 },
            { expectedRevision: 8, revision: 9 },
            { expectedRevision: 9, revision: 10 }
        ]);
        expect(await page.evaluate(() => window.packageRequests)).toEqual([]);
    });
}

async function saveLanguage(page: Page, name: string, locale: string) {
    await selectSettingsSection(page, "appearance");
    const select = page.locator("#settings-locale");
    const lifecycle = await select.evaluateHandle((element) => ({
        opened: new Promise<void>((resolve) => element.addEventListener("opened", () => resolve(), { once: true })),
        closed: new Promise<void>((resolve) => element.addEventListener("closed", () => resolve(), { once: true }))
    }));
    try {
        await select.getByRole("combobox").click();
        await lifecycle.evaluate((events) => events.opened);
        await page.getByRole("option", { name, exact: true }).click();
        await lifecycle.evaluate((events) => events.closed);
    } finally {
        await lifecycle.dispose();
    }
    await expect(page.locator("html")).toHaveAttribute("lang", locale);
}

/** Keep the same browser-fixture App/client; a reload would reset its in-memory settings. */
async function visitFixtureRoute(page: Page, path: string) {
    await page.evaluate((nextPath) => {
        window.history.pushState(null, "", nextPath);
        window.dispatchEvent(new PopStateEvent("popstate"));
    }, path);
    const expectedPath = path === "/settings" ? "/settings/general" : path;
    await expect(page).toHaveURL((url) => url.pathname === expectedPath);
}

async function assertExternalFixtureText(page: Page, path: string) {
    if (path === "/resources/repositories") {
        const table = page.getByRole("table");
        await expect(table.getByText("Example packages", { exact: true })).toBeVisible();
        await expect(table).toContainText("https://packages.example.invalid/index.json");
    } else if (path === "/resources/user-packages") {
        const table = page.getByRole("table");
        await expect(table.getByText("Local avatar tools", { exact: true })).toBeVisible();
        await expect(table).toContainText("com.example.avatar");
        await expect(table).toContainText("1.2.3");
    } else if (path === "/resources/templates") {
        await expect(page.getByRole("table")).toContainText("VRChat Avatars 2022");
        await expect(page.getByRole("table")).toContainText("com.vrclearn.alcomd.templates.vrchat.avatars.2022");
    } else if (path === "/settings") {
        await expect(page.getByRole("table")).toContainText("2022.3.22f1");
        await expect(page.getByRole("table")).toContainText("<private-editor>");
    } else if (path === "/extensions") {
        await expect(page.locator(".extension-list-item h3").filter({ hasText: /^com\.vrclearn\.discord$/ })).toBeVisible();
    } else if (path === "/about") {
        await expect(page.locator(".detail-grid dd").filter({ hasText: /^ALCOMD$/ })).toBeVisible();
        await expect(page.getByText("THIRD_PARTY_NOTICES.md", { exact: true })).toBeVisible();
    }
}
