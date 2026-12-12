// Runs inside the official test window. All business operations use the existing UI.
async function desktopProbe(root) {
    const passed = [];
    const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    const wait = async (description, read) => {
        for (const start = Date.now(); Date.now() - start < 12000; ) {
            const result = read();
            if (result) return result;
            await pause(50);
        }
        throw new Error("Timed out waiting for " + description);
    };
    const visible = (element) => element && element.getClientRects().length > 0 && !element.disabled;
    const click = async (description, selector, label) => {
        const target = await wait(description, () => [...document.querySelectorAll(selector)].find((element) =>
            visible(element) && (!label || label.test(element.textContent.trim()))));
        (target.shadowRoot?.querySelector("button") ?? target).click();
        await pause(140);
    };
    const input = async (selector, value) => {
        const field = await wait(selector, () => {
            const item = document.querySelector(selector);
            return visible(item) && item;
        });
        field.value = value;
        field.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
        await pause(140);
    };
    const dialog = "md-dialog[open]";
    const buttons = ":is(md-text-button,md-filled-tonal-button,md-filled-button,md-outlined-button)";
    const body = ".extension-page";
    const pick = (filename) => input("#extension-field-path", root + "\\" + filename);
    const inspect = () => click("inspect", body + " .extension-page-form " + buttons, /^(Inspect|解析)$/);
    const results = async (count, text) => wait(text, () =>
        document.querySelectorAll(body + " tbody tr").length === count && document.querySelector(body)?.textContent.includes(text));
    const finish = (payload) => window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "extension-desktop-result", payload });
    try {
        await click("extensions", ".navigation-footer .navigation-item", /^(Extensions|扩展|拡張機能)$/);
        await click("install menu", ".alcomd-split-button-menu");
        await click("local file", ".alcomd-split-button-options md-menu-item");
        await input("#extension-package", root + "\\inspector.alcomdextension");
        await click("enable after install", dialog + " md-checkbox");
        await click("review", dialog + " " + buttons, /^(Preview extension|预览扩展|拡張機能をプレビュー)$/);
        await wait("frozen package", () => document.querySelector(dialog + " .extension-review")?.textContent.includes("Unity Package Inspector"));
        passed.push("review");
        await click("install", dialog + " " + buttons, /^(Install extension|安装扩展|拡張機能をインストール)$/);
        await click("close operation", dialog + " " + buttons, /^(Close|关闭|閉じる)$/);
        const row = 'article[aria-label="dev.alcomd.unitypackage-inspector"]';
        await wait("enabled", () => document.querySelector(row + " md-switch")?.selected);
        passed.push("installed and enabled");
        await click("open", row + " " + buttons, /^(Open|打开|開く)$/);
        await pick("拡張機能 Test.unitypackage");
        await click("about", body + " nav " + buttons, /^About$/);
        await click("keep draft", dialog + " " + buttons, /^(Keep editing|继续编辑|編集を続ける)$/);
        await inspect();
        await results(25, "1–25 / 28");
        passed.push("draft and original path", "25 parsed assets");
        await click("next", body + " " + buttons, /^(Next page|下一页|次のページ)$/);
        await results(3, "26–28 / 28");
        await click("refresh", ".extension-chrome " + buttons, /^(Refresh|刷新|更新)$/);
        await results(3, "26–28 / 28");
        passed.push("pagination and refresh");
        await pick("broken.unitypackage");
        await inspect();
        await wait("invalid file message", () => /Cannot read|无法读取|ファイル/.test(document.querySelector(body + " [role=alert]")?.textContent));
        passed.push("invalid package");
        await click("about", body + " nav " + buttons, /^About$/);
        await wait("about text", () => /Shows paths|只读取|パス/.test(document.querySelector(body)?.textContent));
        window.history.back();
        await wait("fresh page", () => document.querySelector("#extension-field-path")?.value === "");
        passed.push("second page", "back");
        await finish({ passed: true, checks: passed });
    } catch (error) {
        await finish({ passed: false, checks: passed, message: String(error), ui: document.body.innerText.slice(0, 1400) });
    }
}
