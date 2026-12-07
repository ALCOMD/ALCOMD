import { useCallback } from "react";
import { ConnectionSettingsList } from "./ConnectionSettingsList";
import { useTranslation } from "./i18n";
import type { GuiRpcClient } from "./rpc";
import { readMcpConnections, type AiConnectionsSnapshot } from "./settings-reads";

const transportLabel = { stdio: "STDIO", http: "HTTP", https: "HTTPS" } as const;
const stageLabel = { accepted: "Connecting", tls: "Connecting", idle: "Idle", active: "Active" } as const;

export function AiClientsSettings({ client, initial }: {
    client: GuiRpcClient;
    initial: PromiseSettledResult<AiConnectionsSnapshot>;
}) {
    const { t } = useTranslation();
    const read = useCallback(() => readMcpConnections(client), [client]);
    return <ConnectionSettingsList title={t("AI clients")} initial={initial} read={read}
        incomplete={snapshot => snapshot.coverageIncomplete || !snapshot.connections || snapshot.connections.truncated}
        toRows={snapshot => {
            const transports = new Map(snapshot.observers.map(observer => [observer.observerId, observer.transport]));
            return (snapshot.connections?.items ?? []).map(connection => {
                const transport = transports.get(connection.observerId);
                return {
                    id: connection.connectionId,
                    clientName: connection.clientName,
                    transport: transport ? transportLabel[transport] : t("Unknown"),
                    status: t(stageLabel[connection.stage]),
                };
            });
        }} />;
}
