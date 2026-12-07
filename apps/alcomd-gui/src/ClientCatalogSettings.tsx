import type { ClientCatalogKind, ClientCatalogListResult } from "@alcomd/sdk";
import { useCallback, useEffect, useRef, useState } from "react";
import { DesktopList } from "./DesktopList";
import { Button } from "./Material";
import { SettingsSection } from "./SettingsSection";
import { useTranslation } from "./i18n";
import { normalizeRequestError, requestErrorMessage } from "./request-errors";
import type { GuiRpcClient } from "./rpc";

const statusLabel = { connecting: "Connecting", idle: "Idle", connected: "Connected", active: "Active", offline: "Offline" } as const;
const transportLabel = { ipc: "IPC", stdio: "STDIO", http: "HTTP", https: "HTTPS" } as const;

export function ClientCatalogSettings({ kind, client, initial }: {
    kind: ClientCatalogKind;
    client: GuiRpcClient;
    initial?: PromiseSettledResult<ClientCatalogListResult>;
}) {
    const { t } = useTranslation();
    const title = kind === "native" ? t("Native clients") : t("AI clients");
    const [lastRead, setLastRead] = useState<PromiseSettledResult<ClientCatalogListResult>>();
    const snapshot = lastRead ?? initial;
    const [busy, setBusy] = useState(false);
    const pending = useRef<object | undefined>(undefined);
    const available = initial !== undefined;
    const refresh = useCallback(async (userInitiated: boolean) => {
        if (pending.current !== undefined) return;
        const request = {};
        pending.current = request;
        if (userInitiated) setBusy(true);
        try {
            const value = await client.clientCatalogList({ kind });
            if (pending.current === request) setLastRead({ status: "fulfilled", value });
        } catch (reason) {
            if (pending.current === request) setLastRead({ status: "rejected", reason });
        } finally {
            if (pending.current === request) {
                pending.current = undefined;
                if (userInitiated) setBusy(false);
            }
        }
    }, [client, kind]);
    useEffect(() => {
        if (!available) return;
        const timer = window.setInterval(() => {
            if (document.visibilityState === "visible") void refresh(false);
        }, 2000);
        return () => {
            window.clearInterval(timer);
            pending.current = undefined;
        };
    }, [available, refresh]);

    if (!available || snapshot === undefined) return <SettingsSection title={title}>
        <p className="field-hint">{t("The Core does not provide a client catalog.")}</p>
    </SettingsSection>;
    const value = snapshot.status === "fulfilled" ? snapshot.value : undefined;
    const partial = value?.coverageIncomplete === true;
    return <SettingsSection title={title} actions={
        <Button type="button" variant="text" disabled={busy} onClick={() => void refresh(true)}>{t("Refresh list")}</Button>
    }>
        {snapshot.status === "rejected" && <p className="field-hint">{t(requestErrorMessage(normalizeRequestError(snapshot.reason).code))}</p>}
        {partial && <p className="field-hint">{t("Some client information could not be displayed.")}</p>}
        {value !== undefined && <DesktopList label={title} columns={[
            { key: "name", header: t("Client name"), cellFlow: "wrap" },
            { key: "transport", header: t("Transport"), cellFlow: "wrap" },
            { key: "status", header: t("Status") },
            { key: "count", header: t("Connection count") },
        ]} rows={value.items.map(entry => ({
            key: entry.clientName ?? "",
            cells: [
                entry.clientName ?? t("Unnamed client"),
                entry.transports.map(transport => transportLabel[transport]).join(", ") || t("Unknown"),
                t(statusLabel[entry.status]),
                entry.connectionCount,
            ],
        }))} emptyMessage={partial ? undefined : t("No clients to display.")} />}
    </SettingsSection>;
}
