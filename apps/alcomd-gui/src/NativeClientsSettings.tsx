import type { ClientInstanceSummary, ClientProgramSummary } from "@alcomd/sdk";
import { useCallback, useEffect, useRef, useState } from "react";
import { DesktopList } from "./DesktopList";
import { LoadingState, useDelayedPending } from "./LoadingState";
import { Button, Dialog, DialogCloseButton, Progress } from "./Material";
import { SettingsSection } from "./SettingsSection";
import { capabilities, useCapability } from "./capabilities";
import { displayPath } from "./display-path";
import { useTranslation } from "./i18n";
import { normalizeRequestError, requestErrorMessage } from "./request-errors";
import type { GuiRpcClient } from "./rpc";
import type { NativeClientsPage } from "./settings-reads";

type RegistryPage<Row> = { coreInstanceId: string; items: Row[]; nextCursor?: string };
const programKindLabels = { gui: "GUI", cli: "CLI", mcp: "MCP" } as const;

function useRegistryPage<Row>(read: (cursor?: string) => Promise<RegistryPage<Row>>, initial?: PromiseSettledResult<RegistryPage<Row>>) {
    const loadOnMount = initial === undefined;
    const [page, setPage] = useState(() => initial?.status === "fulfilled" ? initial.value : undefined);
    const [busy, setBusy] = useState(loadOnMount);
    const [error, setError] = useState(() => initial?.status === "rejected" ? normalizeRequestError(initial.reason).code : undefined);
    const sequence = useRef(0);
    const load = useCallback(async (cursor?: string) => {
        const request = ++sequence.current;
        setBusy(true);
        setError(undefined);
        try {
            const next = await read(cursor);
            if (request === sequence.current) setPage(previous => ({
                ...next, items: cursor && previous && previous.coreInstanceId === next.coreInstanceId ? [...previous.items, ...next.items] : next.items,
            }));
        } catch (caught) {
            if (request === sequence.current) setError(normalizeRequestError(caught).code);
        } finally {
            if (request === sequence.current) setBusy(false);
        }
    }, [read]);
    useEffect(() => {
        if (loadOnMount) void load();
        return () => { ++sequence.current; };
    }, [loadOnMount, load]);
    return { page, load, busy, error };
}

export function NativeClientsSettings({ client, initial }: { client: GuiRpcClient; initial?: PromiseSettledResult<NativeClientsPage> }) {
    const { t } = useTranslation();
    const available = useCapability(capabilities.clientRegistry);
    return available ? <Programs client={client} initial={initial} /> : <SettingsSection title={t("Native clients")}>
        <p className="field-hint">{t("The Core does not provide client discovery.")}</p>
    </SettingsSection>;
}

function Programs({ client, initial }: { client: GuiRpcClient; initial?: PromiseSettledResult<NativeClientsPage> }) {
    const { t } = useTranslation();
    const read = useCallback((cursor?: string) => client.clientsList({ cursor }), [client]);
    const { page, load, error, busy } = useRegistryPage<ClientProgramSummary>(read, initial);
    const showProgress = useDelayedPending(!page && busy);
    const [selected, setSelected] = useState<ClientProgramSummary>();
    return <SettingsSection title={t("Native clients")} actions={
        <Button type="button" variant="text" disabled={busy} onClick={() => void load()}>{t("Refresh list")}</Button>
    }>
        {error && <p role="alert">{t(requestErrorMessage(error))}</p>}
        {showProgress && <Progress label={t("Loading")} />}
        {page && <DesktopList className="settings-native-clients-list" label={t("Native clients")} columns={[
            { key: "name", header: t("Name"), width: "100%", className: "settings-native-client-name" },
            { key: "kind", header: t("Type"), width: 0 },
            { key: "count", header: t("Connections"), width: 0 },
            { key: "actions", header: t("Actions"), width: 0, className: "settings-client-actions" },
        ]} rows={page.items.map(program => ({ key: program.programKey, cells: [
            <><strong title={program.displayName}>{program.displayName}</strong>
                {program.registrationSource === "installation" ? <ExecutablePaths installations={program.installations} />
                    : <small>{program.registrationSource === "discovered" ? t("Registered on first connection") : t("Observed for this session")}</small>}
            </>,
            program.kind === "unknown" ? t("Unknown") : programKindLabels[program.kind],
            program.activeConnectionCount,
            <Button type="button" variant="text" onClick={() => setSelected(program)}>{t("View connections")}</Button>,
        ] }))} emptyMessage={t("No native clients found.")} />}
        {page?.nextCursor && <div className="action-row"><Button type="button" variant="text" disabled={busy} onClick={() => void load(page.nextCursor)}>{t("Load more")}</Button></div>}
        {selected && <Instances key={selected.programKey} client={client} program={selected} onClose={() => { setSelected(undefined); void load(); }} />}
    </SettingsSection>;
}

function ExecutablePaths({ installations }: { installations: ClientProgramSummary["installations"] }) {
    const paths = [...new Set(installations.flatMap(installation => installation.executablePath ? [displayPath(installation.executablePath)] : []))];
    if (paths.length === 0) return <small aria-hidden="true">{"\u00a0"}</small>;
    return <small title={paths.join("\n")}>{paths.join(" · ")}</small>;
}

function Instances({ client, program, onClose }: { client: GuiRpcClient; program: ClientProgramSummary; onClose(): void }) {
    const { t } = useTranslation();
    const read = useCallback((cursor?: string) => client.clientInstancesList({ programKey: program.programKey, cursor }), [client, program.programKey]);
    const { page, load, busy, error } = useRegistryPage<ClientInstanceSummary>(read);
    return <Dialog open title={program.displayName} onClose={onClose} actions={<>
        <Button type="button" variant="text" disabled={busy} onClick={() => void load()}>{t("Refresh list")}</Button>
        <DialogCloseButton variant="text">{t("Close")}</DialogCloseButton>
    </>}>
        {error && <p role="alert">{t(requestErrorMessage(error))}</p>}
        <DesktopList label={t("Core connections")} columns={[
            { key: "connection", header: t("Connection ID"), cellFlow: "wrap" },
            { key: "instance", header: t("Client instance"), cellFlow: "wrap" },
        ]} rows={(page?.items ?? []).flatMap(instance => instance.connections.map(connection => ({ key: connection.connectionId, cells: [
            <div className="settings-client-label"><code>{connection.connectionId}</code><small>{t("Reported by client: {name} {version}", { name: connection.reported.name, version: connection.reported.version })}</small></div>,
            <code>{instance.instanceId}</code>,
        ] })))} emptyMessage={page ? (page.nextCursor ? undefined : t("No active connections.")) : error ? undefined : <LoadingState title={t("Loading")} variant="bar" />} />
        {page?.nextCursor && <Button type="button" variant="text" disabled={busy} onClick={() => void load(page.nextCursor)}>{t("Load more")}</Button>}
    </Dialog>;
}
