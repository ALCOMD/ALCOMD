import { useCallback } from "react";
import { ConnectionSettingsList } from "./ConnectionSettingsList";
import { SettingsSection } from "./SettingsSection";
import { useTranslation } from "./i18n";
import type { GuiRpcClient } from "./rpc";
import { readNativeConnections, type NativeClientsPage } from "./settings-reads";

export function NativeClientsSettings({ client, initial }: {
    client: GuiRpcClient;
    initial?: PromiseSettledResult<NativeClientsPage>;
}) {
    const { t } = useTranslation();
    const read = useCallback(() => readNativeConnections(client), [client]);
    const title = t("Native clients");
    if (initial === undefined) return <SettingsSection title={title}>
        <p className="field-hint">{t("The Core does not provide connection information.")}</p>
    </SettingsSection>;
    return <ConnectionSettingsList title={title} initial={initial} read={read}
        incomplete={snapshot => snapshot.coverageIncomplete}
        toRows={snapshot => snapshot.items.map(connection => ({
            id: connection.connectionId,
            clientName: connection.clientName,
            transport: "IPC",
            status: t("Connected"),
        }))} />;
}
