import { invoke, isTauri } from "@tauri-apps/api/core";
import type { GuiRpcClient } from "./rpc";

async function settleRead<T>(read: Promise<T>): Promise<PromiseSettledResult<T>> {
    return read.then(value => ({ status: "fulfilled", value }), reason => ({ status: "rejected", reason }));
}

export async function readSettingsClients(client: GuiRpcClient, canReadCatalog: boolean) {
    return {
        native: canReadCatalog ? settleRead(client.clientCatalogList({ kind: "native" })) : Promise.resolve(undefined),
        ai: canReadCatalog ? settleRead(client.clientCatalogList({ kind: "ai" })) : Promise.resolve(undefined),
    };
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
