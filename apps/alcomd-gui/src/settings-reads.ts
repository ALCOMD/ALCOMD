import { invoke, isTauri } from "@tauri-apps/api/core";
import type { GuiRpcClient } from "./rpc";

export type NativeClientsPage = Awaited<ReturnType<GuiRpcClient["clientConnectionsList"]>>;
export type AiConnectionsSnapshot = Awaited<ReturnType<GuiRpcClient["mcpTransportSnapshot"]>>;

export async function readNativeConnections(client: GuiRpcClient): Promise<NativeClientsPage> {
    let result = await client.clientConnectionsList({ limit: 100 });
    const items = [...result.items];
    const coreInstanceId = result.coreInstanceId;
    while (result.nextCursor) {
        result = await client.clientConnectionsList({ cursor: result.nextCursor, limit: 100 });
        if (result.coreInstanceId !== coreInstanceId) return result;
        items.push(...result.items);
    }
    return { ...result, items };
}

export function readMcpConnections(client: GuiRpcClient): Promise<AiConnectionsSnapshot> {
    return client.mcpTransportSnapshot({ limit: 100 });
}

async function settleRead<T>(read: Promise<T>): Promise<PromiseSettledResult<T>> {
    return read.then(value => ({ status: "fulfilled", value }), reason => ({ status: "rejected", reason }));
}

export async function readSettingsClients(client: GuiRpcClient, canReadNative: boolean) {
    const native = canReadNative ? settleRead(readNativeConnections(client)) : Promise.resolve(undefined);
    return { native, ai: settleRead(readMcpConnections(client)) };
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
