import { invoke, isTauri } from "@tauri-apps/api/core";
import type { GuiRpcClient } from "./rpc";

export type NativeClientsPage = Awaited<ReturnType<GuiRpcClient["clientsList"]>>;

function settleRead<T>(read: Promise<T>): Promise<PromiseSettledResult<T>> {
    return read.then(value => ({ status: "fulfilled", value }), reason => ({ status: "rejected", reason }));
}

export function readAiClients(client: GuiRpcClient, cursor?: string) {
    const registrations = settleRead(client.aiClientsList({ cursor }));
    const runtime = settleRead(client.aiRuntimeSnapshot({ limit: 100 }));
    return { registrations, runtime, settled: Promise.all([registrations, runtime]) };
}

type AiClientsRead = ReturnType<typeof readAiClients>;
export type AiRegistrationsResult = Awaited<AiClientsRead["registrations"]>;
export type AiRuntimeResult = Awaited<AiClientsRead["runtime"]>;

export function readAiRuntimeUntil(runtime: AiClientsRead["runtime"], deferUntil: number): Promise<AiRuntimeResult | undefined> {
    const remaining = deferUntil - performance.now();
    if (remaining <= 0) return Promise.race([runtime, undefined]);
    return new Promise(resolve => {
        const timer = window.setTimeout(() => resolve(undefined), remaining);
        void runtime.then(result => {
            window.clearTimeout(timer);
            resolve(result);
        });
    });
}

export async function readSettingsClients(client: GuiRpcClient, canReadNative: boolean) {
    const native = canReadNative
        ? Promise.allSettled([client.clientsList({})]).then(([result]) => result)
        : Promise.resolve(undefined);
    return { native, ai: readAiClients(client) };
}

export type SettingsClientsRead = Awaited<ReturnType<typeof readSettingsClients>>;

export type AssociationHandler = "alcomd" | "other" | "none" | "unknown";

export interface DesktopAssociation {
    id: string;
    value: string;
    handler: AssociationHandler;
}

export interface DesktopAssociations {
    protocols: DesktopAssociation[];
    files: DesktopAssociation[];
    canRegisterVcc: boolean;
    vccRegistered: boolean | null;
    canOpenDefaultApps: boolean;
}

export function readDesktopAssociations(): Promise<DesktopAssociations> {
    return invoke("gui_desktop_associations");
}

export async function readSettingsAssociations(client: GuiRpcClient, canReadUnity: boolean) {
    const desktop = Promise.allSettled([isTauri() ? readDesktopAssociations() : undefined]).then(([result]) => result);
    const unity = Promise.allSettled([canReadUnity ? client.unityInstallationsList() : undefined]).then(([result]) => result);
    return { desktop, unity };
}

export type SettingsAssociationsRead = Awaited<ReturnType<typeof readSettingsAssociations>>;
