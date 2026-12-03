import { invoke, isTauri } from "@tauri-apps/api/core";
import type { GuiRpcClient } from "./rpc";

export type NativeClientsPage = Awaited<ReturnType<GuiRpcClient["clientsList"]>>;

export function readAiClients(client: GuiRpcClient, cursor?: string) {
    return Promise.allSettled([
        client.aiClientsList({ cursor }),
        client.aiRuntimeSnapshot({ limit: 100 }),
    ]);
}

export type AiClientsRead = Awaited<ReturnType<typeof readAiClients>>;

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
