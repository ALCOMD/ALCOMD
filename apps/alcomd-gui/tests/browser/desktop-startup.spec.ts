import { expect, test } from "@playwright/test";

for (const colorScheme of ["light", "dark"] as const) {
    test(`desktop reveals the ${colorScheme} shell before Core responds`, async ({ page }) => {
        await page.emulateMedia({ colorScheme });
        await page.addInitScript(() => {
            Object.assign(window, {
                isTauri: true,
                __TAURI_INTERNALS__: {
                    metadata: { currentWindow: { label: "main" } },
                    transformCallback: () => 0,
                    invoke(command: string, args: { background?: number[] }) {
                        if (command !== "gui_reveal_main_window") return new Promise(() => {});

                        const documentRoot = document.documentElement;
                        documentRoot.dataset.revealRequested = JSON.stringify({
                            shellMounted: document.querySelector("#root .app-shell") !== null,
                            surface: getComputedStyle(documentRoot).backgroundColor,
                            background: args.background
                        });
                        return Promise.resolve();
                    }
                }
            });
        });

        await page.goto("/");
        const root = page.locator("html");
        await expect(root).toHaveAttribute("data-reveal-requested", /.+/);
        const reveal = JSON.parse((await root.getAttribute("data-reveal-requested"))!);
        expect(reveal.shellMounted).toBe(true);
        expect(reveal.surface).toBe(`rgb(${reveal.background.join(", ")})`);
        expect(reveal.background.every((channel: number) => colorScheme === "dark" ? channel < 128 : channel > 128)).toBe(true);
    });
}
