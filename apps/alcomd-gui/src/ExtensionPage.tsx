import type { ExtensionPageResult, ExtensionPageSession, ExtensionPagesDispatchParams, ExtensionRecord, PageNode, RpcError } from "@alcomd/sdk";
import { arrowBackIcon } from "@alcomd/ui/icons";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { useReconnect } from "./capabilities";
import { OperationFollow } from "./CoreActions";
import { useWorkspaceInvalidation } from "./core-events-ui";
import { acceptPage, supportsPage } from "./extension-pages";
import { useTranslation } from "./i18n";
import { localizedDisplayText } from "./localized-display";
import { BusyIndicator, Button, Checkbox, Dialog, DialogCloseButton, Icon, LoadingButton, PathField, Progress, TextField } from "./Material";
import { NavigationButton } from "./NavigationButton";
import { PageHeader } from "./PageHeader";
import { normalizeRequestError, operationRequestOutcomeUnknown, requestErrorMessage, writeRecoveryError } from "./request-errors";
import type { GuiRpcClient } from "./rpc";
import { ScrollArea } from "./ScrollArea";

interface PageProps {
    client: GuiRpcClient;
    extensionId: string;
    pageId: string;
    locale: string;
    navigate(path: string): void;
    onDirtyChange(value: boolean): void;
}

interface Session {
    active: boolean;
    pending: boolean;
    identity?: ExtensionPageSession;
    extension?: ExtensionRecord;
}

function pageFor(extension: ExtensionRecord, extensionId: string, pageId: string) {
    if (extension.extensionId !== extensionId) throw { code: "extension_page_invalid" };
    if (extension.quarantineState !== "clear") throw { code: "extension_quarantined" };
    if (extension.desiredState !== "enabled") throw { code: "extension_not_enabled" };
    const page = extension.pages.find(({ id }) => id === pageId);
    if (!page) throw { code: "extension_page_unavailable" };
    if (!supportsPage(page)) throw { code: "extension_page_unsupported" };
    return page;
}

export function ExtensionPage({ client, extensionId, pageId, locale, navigate, onDirtyChange }: PageProps) {
    const { t } = useTranslation();
    const reconnect = useReconnect();
    const [generation, setGeneration] = useState(0);
    const [sessionLocale, setSessionLocale] = useState(locale);
    const session = useRef<Session | undefined>(undefined);
    const [extension, setExtension] = useState<ExtensionRecord>();
    const [view, setView] = useState<ReturnType<typeof acceptPage>>();
    const [draft, setDraft] = useState(new Map<string, string | boolean>());
    const [retry, setRetry] = useState<ExtensionPagesDispatchParams>();
    const [busy, setBusy] = useState(true);
    const [error, setError] = useState<RpcError>();
    const [discard, setDiscard] = useState<"reopen" | "reconnect">();
    const [showRequired, setShowRequired] = useState(false);
    const dirty = draft.size > 0 || retry !== undefined;
    const page = extension?.pages.find(({ id }) => id === pageId);
    const back = `/extensions/${encodeURIComponent(extensionId)}`;

    useEffect(() => {
        onDirtyChange(dirty);
        if (!busy && !dirty) setSessionLocale(locale);
    }, [busy, dirty, locale, onDirtyChange]);
    useEffect(() => () => onDirtyChange(false), [onDirtyChange]);

    useEffect(() => {
        const scope: Session = { active: true, pending: true };
        session.current = scope;
        setError(undefined);
        setExtension(undefined);
        setView(undefined);
        setBusy(true);
        setShowRequired(false);
        const close = () => {
            if (scope.identity) void client.extensionPagesClose(scope.identity).catch(() => {});
            scope.identity = undefined;
        };
        const open = async () => {
            try {
                const { extension: record } = await client.extensionGet(extensionId);
                if (!scope.active) return;
                scope.extension = record;
                setExtension(record);
                pageFor(record, extensionId, pageId);
                const opened = await client.extensionPagesOpen({ extensionId, pageId, locale: sessionLocale });
                if (!opened || opened.extensionId !== extensionId || opened.pageId !== pageId || !opened.sessionId) throw { code: "extension_page_invalid" };
                scope.identity = { extensionId, pageId, sessionId: opened.sessionId };
                if (!scope.active) { close(); return; }
                const checked = acceptPage(opened, scope.identity, 0);
                const { extension: latest } = await client.extensionGet(extensionId);
                if (!scope.active) return;
                pageFor(latest, extensionId, pageId);
                if (latest.lifecycleGeneration !== record.lifecycleGeneration || latest.packageDigest !== record.packageDigest) throw { code: "extension_page_session_stale" };
                setView(checked);
            } catch (caught) {
                close();
                if (scope.active) setError(normalizeRequestError(caught));
            } finally {
                scope.pending = false;
                if (scope.active) setBusy(false);
            }
        };
        void open();
        return () => { scope.active = false; close(); };
    }, [client, extensionId, pageId, generation, sessionLocale]);

    useWorkspaceInvalidation(["extensions"], async () => {
        const scope = session.current;
        if (!scope?.active || !scope.identity || !scope.extension) return;
        try {
            const { extension: updated } = await client.extensionGet(extensionId);
            if (!scope.active) return;
            pageFor(updated, extensionId, pageId);
            if (updated.lifecycleGeneration !== scope.extension.lifecycleGeneration || updated.packageDigest !== scope.extension.packageDigest) {
                throw { code: "extension_page_session_stale" };
            }
        } catch (caught) {
            if (!scope.active) return;
            scope.active = false;
            setBusy(false);
            setError(normalizeRequestError(caught));
        }
    });

    const edit = (id: string, value: string | boolean) => setDraft((previous) => {
        const next = new Map(previous);
        if (value === view?.fields.get(id)) next.delete(id);
        else next.set(id, value);
        return next;
    });
    const field = (id: string) => draft.get(id) ?? view?.fields.get(id);
    const required = (id: string) => view?.required.has(id) && !field(id);
    const request = async (fn: (identity: ExtensionPageSession) => Promise<void>, receipt?: ExtensionPagesDispatchParams) => {
        const scope = session.current;
        if (!scope?.identity || scope.pending) return;
        // Invalidation blocks new actions. Only the original dispatch may recover a receipt.
        if (receipt ? receipt.sessionId !== scope.identity.sessionId : !scope.active) return;
        const identity = scope.identity;
        const current = () => scope === session.current && scope.identity === identity;
        scope.pending = true;
        setBusy(true);
        setError(undefined);
        try { await fn(identity); }
        catch (caught) { if (current()) setError(normalizeRequestError(caught)); }
        finally { scope.pending = false; if (current()) setBusy(false); }
    };
    const choose = (node: Extract<PageNode, { type: "file" }>) => request(async (identity) => {
        const path = await client.selectFile("extensionFile", String(field(node.id)), node.extensions);
        if (session.current?.active && identity === session.current.identity && path !== undefined) edit(node.id, path);
    });
    const send = (action?: string) => request(async (identity) => {
        if (!view || (!action && dirty)) return;
        if (action && !retry && [...view.required].some(required)) {
            setShowRequired(true);
            return;
        }
        const params = action ? retry ?? {
            ...identity, expectedRevision: view.result.revision, action,
            values: Object.fromEntries(new Map([...view.fields, ...draft])),
            idempotencyKey: crypto.randomUUID()
        } : undefined;
        let response: ExtensionPageResult;
        try {
            response = params ? await client.extensionPagesDispatch(params) : await client.extensionPagesRefresh(identity);
        } catch (caught) {
            const failure = writeRecoveryError(normalizeRequestError(caught), !!retry);
            // A busy receipt lookup can still acquire an operation ID after this response.
            const pendingReceipt = !!retry && failure.code === "extension_busy";
            if (identity === session.current?.identity) setRetry(pendingReceipt || operationRequestOutcomeUnknown(failure) ? params : undefined);
            throw failure;
        }
        if (identity !== session.current?.identity || (!session.current.active && !params)) return;
        setView(acceptPage(response, identity, view.result.revision));
        if (!session.current.active) setError(normalizeRequestError({ code: "extension_page_session_stale" }));
        setDraft(new Map());
        setRetry(undefined);
        setShowRequired(false);
    }, action ? retry : undefined);
    const reset = (target: "reopen" | "reconnect") => {
        setDiscard(undefined);
        setDraft(new Map());
        setRetry(undefined);
        setSessionLocale(locale);
        if (target === "reconnect" && reconnect) reconnect();
        else setGeneration((current) => current + 1);
    };
    const invalidated = error && ["extension_page_session_stale", "extension_instance_stale", "extension_quarantined", "extension_not_enabled", "extension_not_installed", "revision_conflict"].includes(error.code);
    const disabled = busy || !!retry || !session.current?.active || !!invalidated;
    function render(node: PageNode): ReactNode {
        const id = "extension-field-" + node.id;
        switch (node.type) {
            case "section": return <section key={node.id} className="extension-page-section" aria-label={node.title}><h2>{node.title}</h2>{node.children.map(render)}</section>;
            case "form": return <div key={node.id} className="extension-page-form" role="group">{node.children.map(render)}</div>;
            case "text": return <p key={node.id}>{node.text}</p>;
            case "error": return <p key={node.id} className="state-panel--error" role="alert">{node.text}</p>;
            case "input": return <TextField key={node.id} id={id} disabled={disabled} required={node.required} label={node.label}
                value={String(field(node.id))} onInput={(value) => edit(node.id, value)} error={!!(showRequired && required(node.id))} errorText={t("Required")} />;
            case "checkbox": return <Checkbox key={node.id} label={node.label} disabled={disabled} checked={!!field(node.id)} onChange={(value) => edit(node.id, value)} />;
            case "file": return <div key={node.id} className="project-target-picker">
                <PathField disabled={disabled} id={id} label={node.label} value={String(field(node.id))} onInput={(value) => edit(node.id, value)} />
                <Button type="button" variant="tonal" disabled={disabled} onClick={() => void choose(node)}>{t("Select")}</Button>
            </div>;
            case "button": return <div key={node.id}><LoadingButton variant="tonal" type="button" disabled={disabled || node.disabled} onClick={() => send(node.action)}>{node.label}</LoadingButton></div>;
            case "detail": return <dl key={node.id} className="dialog-summary"><div><dt>{node.label}</dt><dd>{node.value}</dd></div></dl>;
            case "progress": return <div key={node.id} role="status">{node.label}<Progress label={node.label} value={node.value} /></div>;
            case "table": return <div key={node.id}>
                <div className="extension-page-table" tabIndex={0}>
                    <table><thead><tr>{node.columns.map((column, index) => <th scope="col" key={index}>{column}</th>)}</tr></thead>
                        <tbody>{node.rows.map((row, index) => <tr key={index}>{row.map((value, cell) => <td key={cell}>{value}</td>)}</tr>)}</tbody>
                    </table>
                </div>
                <div className="action-row">
                    {node.previousAction ? <Button type="button" variant="text" disabled={disabled} onClick={() => void send(node.previousAction)}>{t("Previous page")}</Button> : null}
                    {node.nextAction ? <Button type="button" variant="text" disabled={disabled} onClick={() => void send(node.nextAction)}>{t("Next page")}</Button> : null}
                </div>
            </div>;
        }
    }
    return <section className="extension-surface" aria-labelledby="extension-ui-title">
        <PageHeader className="extension-chrome" title={page?.title ?? t("Extension page")} titleId="extension-ui-title"
            leading={<NavigationButton type="button" to={back} variant="text" onClick={() => navigate(back)}><Icon asset={arrowBackIcon} slot="icon" />{t("Extension detail")}</NavigationButton>}
            subtitle={<>{extension && extension.displayName !== extensionId ? <span lang="">{localizedDisplayText(extension, "displayName", locale) ?? extension.displayName} · </span> : null}<code>{extensionId}</code></>}>
            <Button type="button" variant="text" disabled={!view || disabled || dirty} onClick={() => void send()}>{t("Refresh")}</Button>
            <Button type="button" variant="tonal" disabled={busy} onClick={() => dirty ? setDiscard("reopen") : reset("reopen")}>{t("Reopen page")}</Button>
        </PageHeader>
        <ScrollArea className="extension-body alcomd-scroll-area">
            <div className="extension-workspace extension-page" aria-busy={busy}>
                {busy ? <BusyIndicator label={t("Loading page…")} /> : null}
                {error ? <div role="alert" className="state-panel state-panel--error">
                    <p>{t(requestErrorMessage(error.code))}</p><code>{error.code}</code>
                    {error.diagnosticId ? <code>{error.diagnosticId}</code> : null}
                    {retry ? <Button type="button" disabled={busy} onClick={() => void send(retry.action)}>{t("Retry")}</Button> : null}
                    {error.code === "daemon_unavailable" ? <Button type="button" disabled={busy} onClick={() => dirty ? setDiscard("reconnect") : reset("reconnect")}>{t("Reconnect")}</Button> : null}
                </div> : null}
                {extension && extension.pages.length > 1 ? <nav className="action-row" aria-label={t("Pages")}>
                    {extension.pages.map((item) => <Button key={item.id} type="button" aria-current={item.id === pageId ? "page" : undefined}
                        softDisabled={item.id === pageId} disabled={!supportsPage(item)}
                        onClick={() => navigate(`${back}/ui/${encodeURIComponent(item.id)}`)} variant={item.id === pageId ? "filled" : "text"}>{item.title}</Button>)}
                </nav> : null}
                {view?.result.operationId ? <OperationFollow client={client} operationId={view.result.operationId} key={view.result.operationId} /> : null}
                {view?.result.nodes.map(render)}
            </div>
        </ScrollArea>
        <Dialog onClose={() => setDiscard(undefined)} open={!!discard} title={t("Discard unsaved changes?")}>
            <p>{t("Discard the unsaved changes?")}</p>
            <div className="dialog-actions">
                <DialogCloseButton variant="text">{t("Cancel")}</DialogCloseButton>
                <DialogCloseButton afterClose={() => reset(discard!)}>{t("Discard changes")}</DialogCloseButton>
            </div>
        </Dialog>
    </section>;
}
