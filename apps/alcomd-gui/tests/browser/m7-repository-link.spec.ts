import { expect, test } from "@playwright/test";
import { selectSettingsSection } from "./settings-sections";

test("repository links prefill the shared review, queue and require explicit registration", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&resource-lifecycle=1&repository-link-fixture=1");
    const dialog = page.locator("md-dialog[open]");
    await expect(page.getByRole("dialog", { name: "Add repository", exact: true })).toBeVisible();
    await expect(dialog.getByRole("textbox", { name: "Repository URL", exact: true })).toHaveValue("https://repository.test/index.json");
    await expect(dialog.getByRole("textbox", { name: "Header name", exact: true })).toHaveValue("Authorization");
    await expect(page.locator("md-dialog[open] input[type=password]")).toHaveValue("Bearer fixture-link-token");
    const requests = () => page.evaluate(() => window.resourceRequests.filter(({ method }) => method === "repositories.inspect" || method === "repositories.register"));
    expect(await requests()).toEqual([]);

    await page.evaluate(() => {
        window.dispatchEvent(new CustomEvent("fixture-desktop-link", { detail: { kind: "vccRepository", link: "vcc://vpm/addRepo?url=https://ignored.test&url=https://duplicate.test" } }));
        window.dispatchEvent(new CustomEvent("fixture-desktop-link", { detail: { kind: "vccRepository", link: "vcc://vpm/addRepo?url=http://second.test/index.json&future=ignored&headers%5B%5D=X-API-Key%3Afixture-http-token" } }));
    });
    await dialog.getByRole("button", { name: "Review repository", exact: true }).click();
    await expect(dialog.getByText("Uses authentication", { exact: true })).toBeVisible();
    await expect(dialog).not.toContainText("fixture-link-token");
    expect((await requests()).map(({ method }) => method)).toEqual(["repositories.inspect"]);
    await dialog.getByRole("button", { name: "Add repository", exact: true }).click();

    await expect(dialog.getByRole("textbox", { name: "Repository URL", exact: true })).toHaveValue("http://second.test/index.json");
    await expect(dialog.getByRole("textbox", { name: "Header name", exact: true })).toHaveValue("X-API-Key");
    await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toBeHidden();
    expect((await requests()).map(({ method }) => method)).toEqual(["repositories.inspect", "repositories.register"]);
    expect(JSON.stringify(await requests())).not.toContain("fixture-link-token");
});

test("duplicate request headers in a repository link must be corrected before review", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/projects&resource-lifecycle=1&repository-link-fixture=1");
    const dialog = page.locator("md-dialog[open]");
    await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toBeHidden();
    await page.evaluate(() => {
        const link = new URL("vcc://vpm/addRepo?url=https://repository.test/index.json");
        link.searchParams.append("headers[]", "Authorization:Bearer first-fixture");
        link.searchParams.append("headers[]", "Authorization:Bearer second-fixture");
        window.dispatchEvent(new CustomEvent("fixture-desktop-link", { detail: { kind: "vccRepository", link: link.href } }));
    });
    const headers = dialog.getByRole("textbox", { name: "Header name", exact: true });
    const review = dialog.getByRole("button", { name: "Review repository", exact: true });
    const duplicate = dialog.getByRole("alert").filter({ hasText: "Request header names must be unique" });
    await expect(headers).toHaveCount(2);
    await expect(duplicate).toBeVisible();
    await headers.nth(1).fill("authorization");
    await expect(review).toBeDisabled();
    await expect(duplicate).toBeVisible();
    await headers.nth(1).fill("X-Token");
    await expect(duplicate).toHaveCount(0);
    await expect(review).toBeEnabled();
    expect(await page.evaluate(() => window.resourceRequests.some(({ method }) => method === "repositories.inspect"))).toBe(false);
});

test("association rows have checkboxes and a VCC toggle applies the accepted preference", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings&vcc-settings-fixture=1");
    const card = page.getByRole("region", { name: "Link protocols", exact: true });
    await expect(card).toBeHidden();
    await selectSettingsSection(page, "associations");
    const enabled = card.getByRole("checkbox", { name: "vcc://", exact: true });
    const vcc = card.locator(".settings-row").filter({ has: page.getByRole("checkbox", { name: "vcc://", exact: true }) });
    await expect(enabled).toBeChecked();
    await expect(card.getByRole("checkbox")).toHaveCount(3);
    await expect(card.getByRole("button", { name: "Refresh", exact: true })).toHaveCount(1);
    await expect(vcc.getByText("ALCOMD is not registered", { exact: true })).toBeVisible();
    await expect(vcc).toContainText("Another app is the default");
    const files = page.getByRole("region", { name: "File associations", exact: true });
    await expect(files.getByRole("checkbox")).toHaveCount(5);
    await expect(files.getByRole("button", { name: "Refresh", exact: true })).toHaveCount(0);
    await expect(files.locator("dt")).toContainText([".alcomdrepositories", ".alcomdtemplate", ".alcomdextension", ".alcomrepositories", ".alcomtemplate"]);
    await card.getByRole("button", { name: "Open default apps settings", exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.resourceRequests.filter(({ method }) => method === "gui_open_default_apps_settings").length)).toBe(1);
    await card.getByRole("button", { name: "Refresh", exact: true }).click();
    await expect(vcc.getByText("ALCOMD is registered", { exact: true })).toBeVisible();
    const template = files.getByRole("checkbox", { name: "Project template .alcomdtemplate", exact: true });
    const templateRow = files.locator(".settings-row").filter({ has: page.getByRole("checkbox", { name: "Project template .alcomdtemplate", exact: true }) });
    await template.uncheck();
    await expect(templateRow.getByText("ALCOMD is not registered", { exact: true })).toBeVisible();
    await expect(vcc.getByText("ALCOMD is registered", { exact: true })).toBeVisible();
    await enabled.uncheck();
    await expect.poll(() => page.evaluate(() => window.settingsWrites.length)).toBe(2);
    await expect(enabled).toBeEnabled();
    await expect(vcc.getByText("ALCOMD is not registered", { exact: true })).toBeVisible();
    await enabled.check();
    await expect.poll(() => page.evaluate(() => window.settingsWrites.length)).toBe(3);
    await expect(vcc.getByText("ALCOMD is registered", { exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.resourceRequests.filter(({ method }) =>
        method === "gui_refresh_desktop_associations").map(({ params }) => params))).toEqual([
        { defaultIds: [] }, { defaultIds: [] }, { defaultIds: [] }, { defaultIds: [] },
    ]);
    expect(await page.evaluate(() => window.settingsRequests.map(({ update }) => update))).toEqual([
        { integrations: { handleTemplates: false } },
        { integrations: { handleVccLinks: false } },
        { integrations: { handleVccLinks: true } },
    ]);
});

test("Windows association changes only register until the user opens system settings", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings&vcc-settings-fixture=1");
    await selectSettingsSection(page, "associations");
    const rows = page.locator(".settings-association-list .settings-row");
    await expect(rows.getByRole("button")).toHaveCount(0);
    for (const [step, index] of [1, 4].entries()) {
        const row = rows.nth(index);
        const checkbox = row.getByRole("checkbox");
        await checkbox.uncheck();
        await expect.poll(() => page.evaluate(() => window.resourceRequests.filter(({ method }) =>
            method === "gui_refresh_desktop_associations").length)).toBe(step * 2 + 1);
        await expect(row.getByText("ALCOMD is not registered", { exact: true })).toBeVisible();
        await checkbox.check();
        await expect(row.getByText("ALCOMD is registered", { exact: true })).toBeVisible();
    }
    const opened = () => page.evaluate(() => window.resourceRequests.filter(({ method }) =>
        method === "gui_open_default_apps_settings").length);
    expect(await opened()).toBe(0);
    expect(await page.evaluate(() => window.resourceRequests.filter(({ method }) =>
        method === "gui_refresh_desktop_associations").map(({ params }) => params))).toEqual([
        { defaultIds: [] }, { defaultIds: [] }, { defaultIds: [] }, { defaultIds: [] },
    ]);
    await page.getByRole("button", { name: "Open default apps settings" }).click();
    await expect.poll(opened).toBe(1);
});

test("Linux association requests target only the selected item regardless of the current handler", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings&vcc-settings-fixture=linux");
    await selectSettingsSection(page, "associations");
    const rows = page.locator(".settings-association-list .settings-row");
    const ids = ["alcomd", "vcc", "alcom", "repositoryList", "template", "extension", "alcomRepositoryList", "alcomTemplate"];
    await expect(rows.getByRole("button")).toHaveCount(0);
    for (const [index, id] of ids.entries()) {
        const checkbox = rows.nth(index).getByRole("checkbox");
        await checkbox.uncheck();
        await expect.poll(() => page.evaluate(() => window.resourceRequests.filter(({ method }) =>
            method === "gui_refresh_desktop_associations").length)).toBe(index * 2 + 1);
        await checkbox.check();
        await expect.poll(() => page.evaluate(() => window.resourceRequests.filter(({ method }) =>
            method === "gui_refresh_desktop_associations").at(-1)?.params)).toEqual({ defaultIds: [id] });
        await expect(checkbox).toBeEnabled();
    }
    await expect(rows.nth(1)).toContainText("Another app is the default");
    expect(await page.evaluate(() => window.settingsWrites.length)).toBe(16);
});

test("macOS association checkboxes request defaults without changing bundle registration", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings&vcc-settings-fixture=macos");
    await selectSettingsSection(page, "associations");
    const rows = page.locator(".settings-association-list .settings-row");
    await expect(rows.getByRole("button")).toHaveCount(0);
    await expect(rows.first().getByRole("checkbox")).toBeChecked();
    await expect(rows.first().getByRole("checkbox")).toBeDisabled();
    await rows.nth(1).getByRole("checkbox").click();
    await expect.poll(() => page.evaluate(() => window.resourceRequests.filter(({ method }) =>
        method === "gui_refresh_desktop_associations").at(-1)?.params)).toEqual({ defaultIds: ["vcc"] });
    expect(await page.evaluate(() => window.settingsWrites.length)).toBe(0);
});

test("platforms with read-only associations still show the local status", async ({ page }) => {
    await page.goto("/browser-harness.html?route=/settings&vcc-settings-fixture=read-only");
    await selectSettingsSection(page, "associations");
    const protocols = page.getByRole("region", { name: "Link protocols", exact: true });
    const alcom = protocols.locator(".settings-row").filter({ has: page.getByRole("checkbox", { name: "ALCOM (vrc-get) alcom://", exact: true }) });
    await expect(alcom).toContainText("ALCOM (vrc-get)");
    await expect(alcom).toContainText("Another app is the default");
    await expect(protocols.getByRole("checkbox", { name: "vcc://", exact: true })).toBeDisabled();
    await expect(protocols.getByRole("button", { name: "Refresh", exact: true })).toHaveCount(0);
    await protocols.getByRole("button", { name: "Open default apps settings" }).click();
    await expect.poll(() => page.evaluate(() => window.resourceRequests.filter(({ method }) => method === "gui_open_default_apps_settings").length)).toBe(1);
    const files = page.getByRole("region", { name: "File associations", exact: true });
    await expect(files).toContainText("ALCOM repository list");
    await expect(files).toContainText("ALCOM project template");
});
