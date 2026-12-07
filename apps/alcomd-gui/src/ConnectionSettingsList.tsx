import { useCallback, useEffect, useRef, useState } from "react";
import { DesktopList } from "./DesktopList";
import { Button } from "./Material";
import { SettingsSection } from "./SettingsSection";
import { useTranslation } from "./i18n";
import { normalizeRequestError, requestErrorMessage } from "./request-errors";

interface ConnectionRow {
    id: string;
    clientName?: string | null;
    transport: string;
    status: string;
}

export function ConnectionSettingsList<Snapshot>({ title, initial, read, toRows, incomplete }: {
    title: string;
    initial: PromiseSettledResult<Snapshot>;
    read(): Promise<Snapshot>;
    toRows(snapshot: Snapshot): ConnectionRow[];
    incomplete(snapshot: Snapshot): boolean;
}) {
    const { t } = useTranslation();
    const [snapshot, setSnapshot] = useState(initial);
    const [busy, setBusy] = useState(false);
    const pending = useRef<object | undefined>(undefined);
    const refresh = useCallback(async (userInitiated: boolean) => {
        if (pending.current !== undefined) return;
        const request = {};
        pending.current = request;
        if (userInitiated) setBusy(true);
        try {
            const value = await read();
            if (pending.current === request) setSnapshot({ status: "fulfilled", value });
        } catch (reason) {
            if (pending.current === request) setSnapshot({ status: "rejected", reason });
        } finally {
            if (pending.current === request) {
                pending.current = undefined;
                if (userInitiated) setBusy(false);
            }
        }
    }, [read]);
    useEffect(() => {
        const timer = window.setInterval(() => {
            if (document.visibilityState === "visible") void refresh(false);
        }, 2000);
        return () => {
            window.clearInterval(timer);
            pending.current = undefined;
        };
    }, [refresh]);

    const value = snapshot.status === "fulfilled" ? snapshot.value : undefined;
    const rows = value === undefined ? [] : toRows(value);
    const partial = value !== undefined && incomplete(value);
    return <SettingsSection title={title} actions={
        <Button type="button" variant="text" disabled={busy} onClick={() => void refresh(true)}>{t("Refresh list")}</Button>
    }>
        {snapshot.status === "rejected" && <p className="field-hint">{t(requestErrorMessage(normalizeRequestError(snapshot.reason).code))}</p>}
        {partial && <p className="field-hint">{t("Some connections could not be displayed.")}</p>}
        {value !== undefined && <DesktopList label={title} columns={[
            { key: "name", header: t("Client name"), cellFlow: "wrap" },
            { key: "transport", header: t("Transport") },
            { key: "status", header: t("Status") },
            { key: "id", header: t("Connection ID"), cellFlow: "wrap" },
        ]} rows={rows.map(row => ({
            key: row.id,
            cells: [row.clientName || t("Unnamed client"), row.transport, row.status, <code>{row.id}</code>],
        }))} emptyMessage={partial ? undefined : t("No active connections.")} />}
    </SettingsSection>;
}
