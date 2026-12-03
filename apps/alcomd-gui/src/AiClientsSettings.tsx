import { useCallback, useEffect, useRef, useState } from "react";
import { useDelayedPending } from "./LoadingState";
import { Button, Dialog, DialogCloseButton, Progress, TextField } from "./Material";
import { useTranslation } from "./i18n";
import { normalizeRequestError, requestErrorMessage } from "./request-errors";
import type { GuiRpcClient } from "./rpc";
import { AiManagementRequests } from "./AiManagementRequests";
import { AiOAuthSettings } from "./AiOAuthSettings";
import { AiConnectionActivity } from "./AiConnectionActivity";
import { readAiClients, type AiRegistrationsResult, type AiRuntimeResult } from "./settings-reads";

type AiClient = Awaited<ReturnType<GuiRpcClient["aiClientsList"]>>["items"][number];
type Change =
    | { kind: "create"; displayName: string; key: string }
    | { kind: "issue" | "revoke"; target: AiClient; key: string };

export function AiClientsSettings({ client, initialRegistrations: registrations, initialRuntime, pendingRuntime }: {
    client: GuiRpcClient;
    initialRegistrations: AiRegistrationsResult;
    initialRuntime?: AiRuntimeResult;
    pendingRuntime?: Promise<AiRuntimeResult>;
}) {
    const { t } = useTranslation();
    const initialPage = registrations.status === "fulfilled" ? registrations.value : undefined;
    const [items, setItems] = useState<AiClient[]>(() => initialPage?.items ?? []);
    const [cursor, setCursor] = useState(() => initialPage?.nextCursor ?? null);
    const [loading, setLoading] = useState(false);
    const [loaded, setLoaded] = useState(initialPage !== undefined);
    const [error, setError] = useState(() => registrations.status === "rejected" ? normalizeRequestError(registrations.reason).code : undefined);
    const [runtime, setRuntime] = useState(initialRuntime);
    const [runtimePending, setRuntimePending] = useState(pendingRuntime !== undefined);
    const [name, setName] = useState("");
    const [change, setChange] = useState<Change>();
    const [writing, setWriting] = useState(false);
    const [writeError, setWriteError] = useState<string>();
    const [secret, setSecret] = useState<string>();
    const [revision, setRevision] = useState(0);
    const sequence = useRef(0);
    const submitting = useRef(false);

    const load = useCallback(async (after?: string) => {
        const request = ++sequence.current;
        setLoading(true);
        setError(undefined);
        try {
            const [result, nextRuntime] = await readAiClients(client, after).settled;
            if (request !== sequence.current) return;
            setRuntime(nextRuntime);
            setRuntimePending(false);
            if (result.status === "rejected") throw result.reason;
            setItems(previous => after ? [...previous, ...result.value.items] : result.value.items);
            setCursor(result.value.nextCursor);
            setLoaded(true);
        } catch (caught) {
            if (request === sequence.current) setError(normalizeRequestError(caught).code);
        } finally {
            if (request === sequence.current) setLoading(false);
        }
    }, [client]);
    useEffect(() => () => { ++sequence.current; }, [client]);
    useEffect(() => {
        if (pendingRuntime === undefined) return;
        const request = sequence.current;
        let active = true;
        void pendingRuntime.then(result => {
            if (!active || request !== sequence.current) return;
            setRuntime(result);
            setRuntimePending(false);
        });
        return () => { active = false; };
    }, [pendingRuntime]);
    const showProgress = useDelayedPending(!loaded && loading);

    const snapshot = runtime?.status === "fulfilled" ? runtime.value : undefined;
    const connections = snapshot?.connections;
    const incomplete = snapshot?.coverageIncomplete || connections?.truncated;
    const connectionsByClient = new Map<string, string[]>();
    for (const connection of connections?.items ?? []) {
        const existing = connectionsByClient.get(connection.clientId);
        if (existing) existing.push(connection.connectionId);
        else connectionsByClient.set(connection.clientId, [connection.connectionId]);
    }

    function review(next: Change) {
        setWriteError(undefined);
        setChange(next);
    }
    async function apply(asRequest = false) {
        if (!change || submitting.current) return;
        submitting.current = true;
        setWriting(true);
        setWriteError(undefined);
        try {
            if (asRequest) {
                const action = change.kind === "create" ? {kind: "createClient" as const, displayName: change.displayName}
                    : {kind: change.kind === "issue" ? "issueCredential" as const : "revokeClient" as const,
                        clientId: change.target.clientId, expectedRevision: change.target.revision};
                await client.aiRequestCreate({action, idempotencyKey: change.key});
                setRevision(value => value + 1);
            } else if (change.kind === "create") {
                await client.aiClientCreate({ displayName: change.displayName, idempotencyKey: change.key });
                setName("");
            } else {
                const params = { clientId: change.target.clientId, expectedRevision: change.target.revision, idempotencyKey: change.key };
                if (change.kind === "issue") setSecret((await client.aiClientIssueCredential(params)).credential);
                else await client.aiClientRevoke(params);
            }
            setChange(undefined);
            await load();
        } catch (caught) {
            setWriteError(normalizeRequestError(caught).code);
        } finally {
            submitting.current = false;
            setWriting(false);
        }
    }
    return <section className="settings-section" aria-label={t("AI clients")}>
        <h2>{t("AI clients")}</h2>
        <form onSubmit={event => { event.preventDefault(); if (name.trim()) review({ kind: "create", displayName: name, key: crypto.randomUUID() }); }}>
            <TextField label={t("Client name")} value={name} maxLength={128} required onInput={setName} />
            <Button type="submit" disabled={!name.trim()}>{t("Register client")}</Button>
        </form>
        <Button type="button" variant="text" disabled={loading} onClick={() => void load()}>{t("Refresh list")}</Button>
        {error && <p role="alert">{t(requestErrorMessage(error))}</p>}
        {showProgress && <Progress label={t("Loading")} />}
        {loaded && !items.length && <p>{t("No registered AI clients.")}</p>}
        {items.map(item => {
            const ids = connectionsByClient.get(item.clientId) ?? [];
            let count = String(ids.length);
            if (runtimePending) count = t("Loading");
            else if (!connections || (incomplete && ids.length === 0)) count = t("Unknown");
            else if (incomplete) count = t("At least {count}", { count: ids.length });
            return <div className="settings-row" key={item.clientId}>
                <div><strong>{item.displayName}</strong><p><code>{item.clientId}</code></p>
                    <div aria-busy={runtimePending || undefined} aria-label={t("Connections")} className="settings-client-label" role="group">
                        <span>{t("Connections")}</span>
                        <span>{count}</span>
                        {ids.map(id => <code key={id}>{id}</code>)}
                    </div>
                </div>
                {item.revokedAtMs !== null ? <span>{t("Revoked")}</span> : <div className="dialog-actions">
                    <Button type="button" variant="text" onClick={() => review({ kind: "issue", target: item, key: crypto.randomUUID() })}>{t("Issue credential")}</Button>
                    <Button type="button" variant="text" onClick={() => review({ kind: "revoke", target: item, key: crypto.randomUUID() })}>{t("Revoke client")}</Button>
                </div>}
            </div>;
        })}
        {cursor && <Button type="button" disabled={loading} onClick={() => void load(cursor)}>{t("Load more")}</Button>}
        {change && <Dialog open dismissible={!writing} title={change.kind === "create" ? t("Register client") : change.kind === "issue" ? t("Issue credential") : t("Revoke client")}
            onClose={() => setChange(undefined)}>
            <strong>{change.kind === "create" ? change.displayName : change.target.displayName}</strong>
            {change.kind !== "create" && <p><code>{change.target.clientId}</code></p>}
            {change.kind === "issue" && <p>{t("Issuing a credential replaces this client’s current credential.")}</p>}
            {change.kind === "revoke" && <p>{t("Revoking this client permanently ends its access.")}</p>}
            {writeError && <p role="alert">{t(requestErrorMessage(writeError))}</p>}
            <div className="dialog-actions"><DialogCloseButton disabled={writing}>{t("Cancel")}</DialogCloseButton>
                <Button type="button" variant="text" disabled={writing} onClick={() => void apply(true)}>{t("Submit for approval")}</Button>
                <Button disabled={writing} onClick={() => void apply()}>{t("Confirm")}</Button></div>
        </Dialog>}
        {secret && <Dialog open title={t("One-time credential")} onClose={() => setSecret(undefined)}>
            <p>{t("Copy this credential to the AI client before closing.")}</p><code>{secret}</code>
            <DialogCloseButton>{t("Close")}</DialogCloseButton>
        </Dialog>}
        <AiManagementRequests client={client} revision={revision} showSecret={setSecret}
            changed={() => { setRevision(value => value + 1); void load(); }} />
        <AiOAuthSettings client={client} revision={revision} showSecret={setSecret}
            changed={() => setRevision(value => value + 1)} />
        <AiConnectionActivity client={client} initialRuntime={runtime} runtimePending={runtimePending} />
    </section>;
}
