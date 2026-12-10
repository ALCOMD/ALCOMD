import { expect, test } from "@playwright/test";
import { createGuiWriteAttempt } from "../../src/gui-write-attempt";
import { guiRpcClient, type GuiRpcClient } from "../../src/rpc";

test("a view retries only its unacknowledged write with the same arguments and key", async () => {
    type Args = Parameters<GuiRpcClient["repositoryMove"]>;
    const calls: Args[] = [];
    let failure: string | undefined = "write_outcome_unknown";
    const client = {
        async repositoryMove(...args: Args) {
            calls.push(args);
            if (failure) throw { code: failure };
            return { changed: true, replayed: false };
        },
    };
    const write = createGuiWriteAttempt(client);
    const move = () => write("repositoryMove", "first", "second", "order");
    await expect(move()).rejects.toMatchObject({ code: failure });
    failure = undefined;
    await move();
    expect(calls[1]).toEqual(calls[0]);
    await move();
    expect(calls[2]![3]).not.toEqual(calls[1]![3]);

    failure = "internal_error";
    await expect(move()).rejects.toMatchObject({ code: failure });
    await expect(move()).rejects.toMatchObject({ code: failure });
    expect(calls[4]![3]).not.toEqual(calls[3]![3]);
    const otherView = createGuiWriteAttempt(client);
    failure = "revision_conflict";
    await expect(otherView("repositoryMove", "first", null, "order")).rejects.toMatchObject({ code: failure });
    expect(calls[5]![3]).not.toEqual(calls[4]![3]);
    failure = undefined;
    await otherView("repositoryMove", "first", null, "order");
    expect(calls[6]![3]).not.toEqual(calls[5]![3]);
    expect(calls.every((args) => typeof args[3] === "string")).toBe(true);
});

test("a failed reconnect cannot settle the first write or discard its recovery key", async () => {
    type Args = Parameters<GuiRpcClient["repositoryMove"]>;
    const calls: Args[] = [];
    const failures = ["daemon_unavailable", "write_outcome_unknown", "daemon_unavailable", "daemon_start_timeout", "store_unavailable", "data_schema_unsupported"];
    const write = createGuiWriteAttempt({
        async repositoryMove(...args: Args) {
            calls.push(args);
            const code = failures.shift();
            if (code) throw { code };
            return { changed: true, replayed: true };
        },
    });
    const move = () => write("repositoryMove", "first", "second", "order");
    await expect(move()).rejects.toMatchObject({ code: "daemon_unavailable" });
    for (let attempt = 0; attempt < 5; attempt += 1) {
        await expect(move()).rejects.toMatchObject({ code: "write_outcome_unknown" });
    }
    await expect(move()).resolves.toMatchObject({ replayed: true });
    expect(calls).toHaveLength(7);
    expect(calls[0]).not.toEqual(calls[1]);
    expect(calls.slice(1)).toEqual(Array.from({ length: 6 }, () => calls[1]));
});

test("the native GUI wrapper retries the exact external write through a failed startup", async () => {
    const calls: Array<{ command: string; args: unknown }> = [];
    const failures = ["write_outcome_unknown", "daemon_start_timeout"];
    const originalWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
        configurable: true,
        value: {
            __TAURI_INTERNALS__: {
                async invoke(command: string, args: unknown) {
                    calls.push({ command, args });
                    const code = failures.shift();
                    if (code !== undefined) throw { code };
                    return { replayed: true };
                },
            },
        },
    });
    try {
        const exportList = () => guiRpcClient.repositoryListExportFile("D:/Outside/Repositories.alcomdrepositories", "fingerprint", true);
        await expect(exportList()).rejects.toMatchObject({ code: "write_outcome_unknown" });
        await expect(exportList()).rejects.toMatchObject({ code: "write_outcome_unknown" });
        await expect(exportList()).resolves.toMatchObject({ replayed: true });
        expect(calls).toEqual([calls[0], calls[0], calls[0]]);
        expect(calls[0]).toMatchObject({ command: "gui_repository_list_export_file", args: { idempotencyKey: expect.any(String) } });
    } finally {
        if (originalWindow === undefined) Reflect.deleteProperty(globalThis, "window");
        else Object.defineProperty(globalThis, "window", originalWindow);
    }
});
