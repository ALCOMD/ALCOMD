import { expect, test } from "@playwright/test";

test("Settings lists connected programs and opens read-only connection details", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fsettings&state=ready&nativeConnections=1");
    await page.getByRole("button", { name: "Clients", exact: true }).click();
    const programs = page.getByRole("region", { name: "Native clients" });
    for (const [name, kind] of [["Installed GUI", "GUI"], ["Installed CLI", "CLI"], ["Installed MCP adapter", "MCP"]] as const) {
        const program = programs.getByRole("row", { name: new RegExp(name) });
        await expect(program.getByRole("cell", { name: kind, exact: true })).toBeVisible();
        await expect(program.getByRole("cell", { name: "1", exact: true })).toBeVisible();
        await program.getByRole("button", { name: "View connections" }).click();
        const dialog = page.locator("md-dialog[open]");
        const row = dialog.getByRole("table", { name: "Core connections" }).getByRole("row", { name: /connection-fixture/ });
        await expect(row.getByText(`Reported by client: self-reported ${kind} 1.0`)).toBeVisible();
        await expect(row.getByText("instance-fixture")).toBeVisible();
        await expect(dialog.getByRole("button", { name: /disconnect/i })).toHaveCount(0);
        await dialog.getByRole("button", { name: "Close", exact: true }).click();
        await expect(dialog).toHaveCount(0);
    }
});

test("Settings keeps registered native programs and opens their empty connection details", async ({ page }) => {
    await page.goto("/browser-harness.html?route=%2Fsettings&state=ready");
    await page.getByRole("button", { name: "Clients", exact: true }).click();
    const programs = page.getByRole("region", { name: "Native clients" });
    for (const [name, kind] of [["Offline program", "GUI"], ["Installed CLI", "CLI"], ["Installed MCP adapter", "MCP"], ["Discovered program", "Unknown"]] as const) {
        const program = programs.getByRole("row", { name: new RegExp(name) });
        await expect(program.getByRole("cell", { name: kind, exact: true })).toBeVisible();
        await expect(program.getByRole("cell", { name: "0", exact: true })).toBeVisible();
        await program.getByRole("button", { name: "View connections" }).click();
        const dialog = page.locator("md-dialog[open]");
        await expect(dialog.getByRole("heading", { name, exact: true })).toBeVisible();
        await expect(dialog.getByRole("cell", { name: "No active connections.", exact: true })).toBeVisible();
        await dialog.getByRole("button", { name: "Close", exact: true }).click();
        await expect(dialog).toHaveCount(0);
    }
    const discovered = programs.getByRole("row", { name: /Discovered program/ });
    await expect(discovered.getByText("Registered on first connection", { exact: true })).toBeVisible();
    await expect(discovered.getByText("Observed for this session")).toHaveCount(0);
    await expect(programs.getByRole("row", { name: /Temporary program/ }).getByText("Observed for this session")).toBeVisible();
    const nativeRows = programs.getByRole("table").locator("tbody tr[data-row-key]");
    await expect(nativeRows).toHaveCount(6);
    await expect(programs.getByRole("button", { name: "View connections", exact: true })).toHaveCount(6);
    await expect.poll(() => nativeRows.evaluateAll(rows => new Set(rows.map(row => row.getBoundingClientRect().height)).size)).toBe(1);
});

test("Settings displays executable paths below each registered program name", async ({ page }) => {
    await page.setViewportSize({ width: 900, height: 760 });
    await page.goto("/browser-harness.html?route=%2Fsettings&state=ready");
    await page.getByRole("button", { name: "Clients", exact: true }).click();
    const programs = page.getByRole("table", { name: "Native clients" });
    await expect(programs.getByRole("columnheader")).toHaveText(["Name", "Type", "Connections", "Actions"]);
    const gui = programs.getByRole("row", { name: /Installed GUI/ });
    const readableWindowsPath = "C:\\ALCOMD\\alcomd-gui.exe";
    const guiPath = gui.getByRole("cell", { name: `Installed GUI ${readableWindowsPath}`, exact: true }).locator("strong + small");
    await expect(guiPath).toHaveText(readableWindowsPath);
    await expect(guiPath).toHaveAttribute("title", readableWindowsPath);
    expect(await guiPath.evaluate(element => {
        const name = element.previousElementSibling!.getBoundingClientRect();
        const path = element.getBoundingClientRect();
        return path.left === name.left && path.top >= name.bottom;
    })).toBe(true);

    const cli = programs.getByRole("row", { name: /Installed CLI/ });
    const fullCliPath = "/opt/" + "nested-directory/".repeat(14) + "alcomd-cli";
    const truncatedPath = cli.locator("strong + small");
    await expect(cli.getByRole("cell", { name: "0", exact: true })).toBeVisible();
    await expect(truncatedPath).toHaveText(fullCliPath);
    await expect(truncatedPath).toHaveAttribute("title", fullCliPath);
    await expect(truncatedPath).toHaveCSS("text-overflow", "ellipsis");
    await expect(truncatedPath).toHaveCSS("white-space", "nowrap");
    await expect.poll(() => truncatedPath.evaluate(element => element.clientWidth > 0 && element.scrollWidth > element.clientWidth)).toBe(true);
    await expect.poll(async () => new Set(await Promise.all([cli, gui].map(row => row.evaluate(element => element.getBoundingClientRect().height)))).size).toBe(1);

    const mcp = programs.getByRole("row", { name: /Installed MCP adapter/ });
    await expect(mcp.getByText("/home/alcomd/bin/alcomd-mcp · /usr/bin/alcomd-mcp", { exact: true }))
        .toHaveAttribute("title", "/home/alcomd/bin/alcomd-mcp\n/usr/bin/alcomd-mcp");
    const offline = programs.getByRole("row", { name: /Offline program/ });
    await expect(offline.getByRole("cell", { name: "Offline program", exact: true })).toBeVisible();
    await expect(offline.locator("strong + small")).toHaveAttribute("aria-hidden", "true");
    await expect(offline.locator("strong + small")).toHaveText("");
});
