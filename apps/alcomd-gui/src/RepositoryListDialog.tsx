import type { RepositorySnapshot } from "./core-models";
import { repositoryDisplayName, isIntrinsicRepository } from "./repository-display";
import { displayPath } from "./display-path";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { RepositoryListImportItem, RepositoryListImportPreview, RepositoryListImportPreviewParams, RepositoryListInspection, RepositoryListPreview, RepositoryListExportResult, RpcError } from "@alcomd/sdk";
import type { GuiRpcClient } from "./rpc";
import { OperationFollow, RegisterRepositoryPanel, useActionScope } from "./CoreActions";
import { Button, Checkbox, Dialog, DialogCloseButton, MenuItem, PathField, Progress, useDialogActive } from "./Material";
import { FilePicker } from "./FilePicker";
import { SplitButton } from "./SplitButton";
import { UtilityActionDialog } from "./UtilityActionDialog";
import { ScrollArea } from "./ScrollArea";
import { useTranslation } from "./i18n";
import { useCoreEvents } from "./core-events-ui";
import { capabilities, capabilityUnavailableTitle, useCapability } from "./capabilities";
import { normalizeRequestError, operationRequestOutcomeUnknown, requestErrorMessage, writeRecoveryError } from "./request-errors";
import "./RepositoryListDialog.css";

export function RepositoryToolbar({ repositories, client, onChanged }: { repositories: RepositorySnapshot[]; client: GuiRpcClient; onChanged(): void }) {
    const { t } = useTranslation();
    const manage = useCapability(capabilities.repositoriesRegistry);
    const files = useCapability(capabilities.repositoriesListFiles);
    const importAvailable = useCapability(capabilities.repositoriesListImport);
    const [dialog, setDialog] = useState<"add" | "import" | "export">();
    const menu = useRef<HTMLElement | null>(null);
    const primary = useRef<HTMLElement | null>(null);
    const previous = useRef<typeof dialog>(undefined);
    useEffect(() => {
        if (previous.current !== undefined && dialog === undefined) (previous.current === "add" ? primary : menu).current?.focus();
        previous.current = dialog;
    }, [dialog]);
    const close = () => setDialog(undefined);
    return <>
        <SplitButton disabled={!manage} label={t("Add repository")} menuButtonRef={menu} primaryRef={primary} menuLabel={t("Repository list actions")} onClick={() => setDialog("add")} title={capabilityUnavailableTitle(manage, capabilities.repositoriesRegistry, t)}>
            <MenuItem disabled={!files || !manage || !importAvailable} label={t("Import list")} onClick={() => setDialog("import")} title={capabilityUnavailableTitle(files, capabilities.repositoriesListFiles, t) ?? capabilityUnavailableTitle(importAvailable, capabilities.repositoriesListImport, t)} />
            <MenuItem disabled={!files} label={t("Export list")} onClick={() => setDialog("export")} title={capabilityUnavailableTitle(files, capabilities.repositoriesListFiles, t)} />
        </SplitButton>
        {dialog === "add" ? <UtilityActionDialog title={t("Add repository")} onClose={close}><RegisterRepositoryPanel client={client} onChanged={onChanged} /></UtilityActionDialog> : null}
        {dialog === "import" ? <ImportRepositoryList client={client} onChanged={onChanged} onClose={close} /> : null}
        {dialog === "export" ? <ExportRepositoryList repositories={repositories} client={client} onClose={close} /> : null}
    </>;
}

const safeError = (caught: unknown): RpcError => ({ code: typeof caught === "object" && caught !== null && "code" in caught && typeof caught.code === "string" ? caught.code : "internal_error", message: "Repository list request failed" });

function CommitRepositoryImport({ disabled, label, onConfirm }: { disabled: boolean; label: string; onConfirm(): void }) {
    const dialogActive = useDialogActive();
    return <Button disabled={disabled} onClick={() => { if (dialogActive()) onConfirm(); }} type="button">{label}</Button>;
}

function RepositoryImportPackages({ item, readPage, disabled }: {
    item: RepositoryListImportPreview["items"][number];
    readPage(offset: number): Promise<string[]>;
    disabled: boolean;
}) {
    const { t } = useTranslation();
    const [packages, setPackages] = useState(item.packages ?? []);
    const [error, setError] = useState<string>();
    const [loading, setLoading] = useState(false);
    const pending = useRef(false);
    const load = async () => {
        if (pending.current || disabled) return;
        pending.current = true;
        setLoading(true);
        setError(undefined);
        try {
            const names = await readPage(packages.length);
            setPackages([...packages, ...names]);
        } catch (caught) { setError(normalizeRequestError(caught).code); }
        finally { pending.current = false; setLoading(false); }
    };
    return <details className="repository-list-packages">
        <summary>{t("{count} packages", { count: item.packageCount ?? packages.length })}</summary>
        {packages.length > 0 ? <ul>{packages.map((name, index) => <li key={index}>{name}</li>)}</ul> : null}
        {error ? <span className="repository-list-error" role="alert">{t(requestErrorMessage(error))}</span> : null}
        {(item.packageCount ?? 0) > packages.length
            ? <Button disabled={disabled || loading} onClick={() => void load()} type="button" variant="text">{t(loading ? "Loading…" : "Load more")}</Button>
            : null}
    </details>;
}

export function ImportRepositoryList({ client, initialPath, onChanged, onClose }: {
    client: GuiRpcClient; initialPath?: string; onChanged?(): void; onClose(): void;
}) {
    const { t } = useTranslation();
    const events = useCoreEvents();
    const current = useActionScope(client);
    const [path, setPath] = useState(initialPath ?? "");
    const [choosing, setChoosing] = useState(false);
    const [preview, setPreview] = useState<{ path: string; inspection: RepositoryListInspection }>();
    const [importPreview, setImportPreview] = useState<RepositoryListImportPreview>();
    const [results, setResults] = useState<RepositoryListImportItem[]>();
    const [overwriteExisting, setOverwriteExisting] = useState(true);
    const [finished, setFinished] = useState(false);
    const [busyAction, setBusyAction] = useState<"reading" | "preparing" | "adding">();
    const [stopping, setStopping] = useState(false);
    const [error, setError] = useState<RpcError>();
    const pending = useRef(false);
    const cancelRead = useRef(false);
    const activeImport = useRef<string | undefined>(undefined);
    const [batchId, setBatchId] = useState<string>();
    useEffect(() => events?.subscribeAcceptedTasks(task => {
        if (task.batch?.key === activeImport.current && task.batch?.method.startsWith("repositories.listImport.")) setBatchId(task.operationId);
    }), [events]);
    const unacknowledgedPreview = useRef<RepositoryListImportPreviewParams | undefined>(undefined);
    const unacknowledgedImport = useRef<string | undefined>(undefined);
    const reviewHeading = useRef<HTMLParagraphElement>(null);
    useEffect(() => () => {
        cancelRead.current = true;
        if (activeImport.current !== undefined) void client.repositoryListImportCancel(activeImport.current).catch(() => {});
    }, [client]);
    useLayoutEffect(() => {
        if (importPreview) reviewHeading.current?.focus();
    }, [importPreview]);

    const inspection = preview?.inspection;
    const entries = inspection?.entries ?? [];
    const native = inspection?.format === "native";
    const candidateCount = entries.filter(({ status }) => status === "candidate" || (native && overwriteExisting && status === "duplicate")).length;
    const readyCount = importPreview?.items.filter(({ status }) => status === "ready" || status === "update").length ?? 0;
    const failedPreparation = importPreview?.items.some(({ status }) => status === "failed") ?? false;
    const busy = busyAction !== undefined;
    const begin = (action: NonNullable<typeof busyAction>) => {
        setBatchId(undefined);
        pending.current = true;
        cancelRead.current = false;
        setStopping(false);
        setBusyAction(action);
        setError(undefined);
    };
    const end = () => { pending.current = false; if (current()) setBusyAction(undefined); };
    const read = async (selectedPath: string) => {
        if (pending.current || selectedPath.trim() === "") return;
        unacknowledgedImport.current = undefined;
        unacknowledgedPreview.current = undefined;
        setPath(selectedPath);
        setPreview(undefined);
        setImportPreview(undefined);
        setResults(undefined);
        setFinished(false);
        begin("reading");
        try {
            const inspection = await client.repositoryListImportInspect(selectedPath);
            if (!current() || cancelRead.current) return;
            setPreview({ path: selectedPath, inspection });
        } catch (caught) { if (current() && !cancelRead.current) setError(normalizeRequestError(caught)); }
        finally { end(); }
    };
    const previewParams = (idempotencyKey: string): RepositoryListImportPreviewParams | undefined => preview === undefined ? undefined : {
        path: preview.path,
        expectedFingerprint: preview.inspection.fingerprint,
        idempotencyKey,
        ...(native ? { overwriteExisting } : {})
    };
    const prepare = async (previousPreviewId?: string) => {
        if (!current() || pending.current || candidateCount === 0) return;
        const recovery = unacknowledgedPreview.current;
        const params = recovery ?? previewParams(crypto.randomUUID());
        if (params === undefined) return;
        const request = recovery
            ?? { ...params, ...(previousPreviewId === undefined ? {} : { previousPreviewId }) };
        begin("preparing");
        activeImport.current = request.idempotencyKey;
        unacknowledgedPreview.current = undefined;
        try {
            const prepared = await client.repositoryListImportPreview(request);
            if (current()) setImportPreview(prepared);
        } catch (caught) {
            if (current()) {
                const failure = writeRecoveryError(normalizeRequestError(caught), recovery !== undefined);
                if (operationRequestOutcomeUnknown(failure)) unacknowledgedPreview.current = request;
                setError(failure);
                if (failure.code === "repository_list_changed" || failure.code === "repository_list_preview_expired") {
                    setPreview(undefined);
                    setImportPreview(undefined);
                }
            }
        } finally {
            activeImport.current = undefined;
            end();
        }
    };
    const readPackages = async (preparedPreviewId: string, line: number, offset: number) => {
        if (!current()) return [];
        const page = await client.repositoryListImportListPackages({ previewId: preparedPreviewId, line, offset });
        if (page.packages.length === 0) {
            throw { code: "repository_list_changed" };
        }
        return page.packages;
    };
    const register = async () => {
        if (!current() || pending.current || finished || !importPreview || readyCount === 0) return;
        begin("adding");
        const recovery = unacknowledgedImport.current;
        const key = recovery ?? crypto.randomUUID();
        unacknowledgedImport.current = undefined;
        activeImport.current = key;
        let expired = false;
        try {
            const { items } = await client.repositoryListImportApply({ previewId: importPreview.previewId, idempotencyKey: key });
            if (current()) setResults(items);
        } catch (caught) {
            const failure = writeRecoveryError(normalizeRequestError(caught), recovery !== undefined);
            if (operationRequestOutcomeUnknown(failure)) {
                unacknowledgedImport.current = key;
            }
            expired = failure.code === "repository_list_changed" || failure.code === "repository_list_preview_expired";
            if (current()) {
                setError(failure);
                if (expired) {
                    setPreview(undefined);
                    setImportPreview(undefined);
                }
            }
        } finally {
            activeImport.current = undefined;
            end();
            if (current() && !expired) {
                setFinished(unacknowledgedImport.current === undefined);
                if (events && (native || onChanged === undefined)) events.invalidate("repositories", true);
                else onChanged?.();
            }
        }
    };
    const stop = async () => {
        if (busyAction === "reading") {
            cancelRead.current = true;
            setStopping(true);
            return;
        }
        const key = activeImport.current;
        if (key === undefined || stopping) return;
        setStopping(true);
        setError(undefined);
        try {
            const { stopped } = await client.repositoryListImportCancel(key);
            if (!stopped && current() && activeImport.current === key) setStopping(false);
        } catch (caught) {
            if (current() && activeImport.current === key) {
                setError(normalizeRequestError(caught));
                setStopping(false);
            }
        }
    };
    const byLine = new Map(results?.map((item) => [item.line, item]));
    const preparedByLine = new Map(importPreview?.items.map((item) => [item.line, item]));
    const counts = { added: 0, updated: 0, failed: 0, unknown: 0, unprocessed: 0 };
    for (const { status } of results ?? []) if (status !== "existing") counts[status] += 1;
    const labels = { candidate: "To import", duplicate: "Duplicate", invalid: "Invalid", unsupported: "Unsupported", ready: "Ready to add", update: "Update configuration", failed: "Failed", updated: "Updated", added: "Added", unknown: "Result unknown", existing: "Already added", unprocessed: "Not processed" } as const;
    const retryImport = unacknowledgedImport.current !== undefined;
    const retryPreview = unacknowledgedPreview.current !== undefined;
    const actions = busyAction === "preparing" ? <DialogCloseButton variant="text">{t("Cancel")}</DialogCloseButton>
        : busy ? <Button disabled={stopping} onClick={() => void stop()} type="button" variant="text">{busyAction === "adding" ? t("Stop import") : t("Stop after current request")}</Button>
        : finished ? <DialogCloseButton variant="text">{t("Close")}</DialogCloseButton>
        : importPreview ? <>
            <CommitRepositoryImport disabled={readyCount === 0 || retryPreview} onConfirm={() => void register()} label={retryImport ? t("Retry") : t(native ? "Apply {count} repository configurations" : "Add {count} repositories", { count: readyCount })} />
            <DialogCloseButton variant="text">{t("Cancel")}</DialogCloseButton>
            {!retryImport && (retryPreview || failedPreparation) ? <Button onClick={() => void prepare(importPreview.previewId)} type="button" variant="text">{t(retryPreview ? "Retry" : "Retry failed repositories")}</Button> : null}
        </>
        : inspection ? <>
            <Button onClick={() => { unacknowledgedPreview.current = undefined; setPreview(undefined); }} type="button" variant="text">{t("Back")}</Button>
            <Button disabled={candidateCount === 0} onClick={() => void prepare()} type="button">{t(retryPreview ? "Retry" : "Continue")}</Button>
        </> : <>
            <DialogCloseButton disabled={choosing} variant="text">{t("Cancel")}</DialogCloseButton>
            <Button disabled={choosing || path.trim() === ""} onClick={() => void read(path)} type="button">{t("Confirm")}</Button>
        </>;
    return <Dialog wide={inspection !== undefined} open dismissible={(!busy || busyAction === "preparing") && !choosing} title={t("Import list")} onClose={onClose} actions={actions}>
        {inspection ? null : <>
            <p>{t("Import an ALCOMD repository configuration file or a legacy text list. Configuration files also restore names, ordering and package switches. Other repositories are kept.")}</p>
            {initialPath === undefined
                ? <FilePicker client={client} kind="file" choosePath={() => client.selectRepositoryListFile("open", path)} disabled={busy}
                    label={t("Repository list file")} value={path} onChoosingChange={setChoosing}
                    onPathChange={(next) => { setPath(next); setError(undefined); }} />
                : <PathField label={t("Repository list file")} value={path} readOnly />}
        </>}
        {error ? <div role="alert" data-notification-error={error.code}><p>{t(requestErrorMessage(error.code))}</p><code>{error.code}</code>{error.diagnosticId === undefined ? null : <p><code>{error.diagnosticId}</code></p>}</div> : null}
        {inspection ? <>
            {native && importPreview === undefined ? <Checkbox checked={overwriteExisting} disabled={busy || retryPreview} label={t("Overwrite existing repository configuration")} onChange={setOverwriteExisting} /> : null}
            {importPreview === undefined ? <p>{native ? t(overwriteExisting ? "{count} repository configurations will be applied. Repositories absent from the file are kept." : "{count} new repositories will be added. Existing repository configuration is kept.", {count: candidateCount}) : t("{count} entries · {ignored} blank or comment lines", { count: entries.length, ignored: inspection.ignoredLines })}</p>
                : !finished && !retryImport ? <p ref={reviewHeading} tabIndex={-1}>{t("Review the repositories and packages before importing.")}</p> : null}
            {results === undefined ? null : <div aria-live="polite" data-notification-result="repositoryListImportApply repositoryRegister">
                <p>{t(native ? "Added: {added} · Updated: {updated} · Failed: {failed} · Unknown: {unknown} · Not processed: {pending}" : "Added: {added} · Failed: {failed} · Unknown: {unknown} · Not processed: {pending}", { added: counts.added, updated: counts.updated, failed: counts.failed, unknown: counts.unknown, pending: counts.unprocessed })}</p>
            </div>}
            {retryImport ? <p>{t("Completed additions are kept. Retry to recover the import result.")}</p> : null}
            {finished && (counts.unknown > 0 || results === undefined) ? <p>{t("Completed additions are kept. Check the repository list before importing again.")}</p> : null}
            <ScrollArea className="repository-list-entries"><ul className="repository-list-items">{entries.map((entry) => {
                const outcome = byLine.get(entry.line);
                const prepared = preparedByLine.get(entry.line);
                const status = outcome?.status ?? prepared?.status;
                const code = outcome && "code" in outcome ? outcome.code : prepared?.code;
                return <li key={entry.line}>
                    <div><strong>{t(native ? "Entry {line}" : "Line {line}", { line: entry.line })}</strong><span>{t(status !== undefined ? labels[status] : native && entry.status === "duplicate" ? overwriteExisting ? "Update configuration" : "Already added" : labels[entry.status])}</span></div>
                    {prepared?.name ? <strong>{prepared.name}</strong> : null}
                    {entry.source ? <code>{entry.source.kind === "remote" ? entry.source.url : displayPath(entry.source.path)}</code> : null}
                    {entry.configuration ? <span>{entry.configuration.displayName ?? ""} · {t(entry.configuration.enabled ? "Enabled" : "Disabled")} · {t("{count} packages disabled", {count:entry.configuration.disabledPackageIds.length})}</span> : null}
                    {entry.credentialsConfigured ? <span>{t("Uses authentication")}</span> : null}
                    {entry.reason ? <span>{t(requestErrorMessage(entry.reason))}</span> : null}
                    {code ? <span className="repository-list-error">{t(requestErrorMessage(code))}</span> : null}
                    {importPreview && prepared?.packageCount !== undefined && !finished ? <RepositoryImportPackages key={importPreview.previewId} disabled={busy} item={prepared} readPage={(offset) => readPackages(importPreview.previewId, entry.line, offset)} /> : null}
                </li>;
            })}</ul></ScrollArea>
        </> : null}
        {busy ? <div className="repository-list-progress" aria-live="polite">{batchId
            ? <OperationFollow client={client} operationId={batchId}>{operation => <Progress label={t("Repository list progress")} max={100} value={operation?.progress?.overallPercent} />}</OperationFollow>
            : <Progress label={t("Repository list progress")} />}<span>{busyAction === "reading" ? t("Loading…") : busyAction === "preparing" ? t("Downloading repository previews…") : stopping ? t("Stopping import…") : t("Adding repositories…")}</span></div> : null}
    </Dialog>;
}

function ExportRepositoryList({ repositories, client, onClose }: { repositories: RepositorySnapshot[]; client: GuiRpcClient; onClose(): void }) {
    const { t, locale } = useTranslation();
    const current = useActionScope(client);
    const [preview, setPreview] = useState<RepositoryListPreview>();
    const [confirmed, setConfirmed] = useState(false);
    const [busy, setBusy] = useState(false);
    const pending = useRef(false);
    const [error, setError] = useState<RpcError>();
    const [saved, setSaved] = useState<RepositoryListExportResult>();
    const [rows] = useState(() => repositories.flatMap((repo) => repo.repositoryId === undefined ? [] : [{
        id: repo.repositoryId, repo, intrinsic: isIntrinsicRepository(repo)
    }]));
    const [selected, setSelected] = useState(() => new Set(rows.filter(row => !row.intrinsic).map(row => row.id)));
    const includeIntrinsic = rows.some(row => row.intrinsic && selected.has(row.id));
    const repositoryIds = rows.filter(row => selected.has(row.id)).map(row => row.id);
    const [refresh, setRefresh] = useState(0);
    const [destinationFile, setDestinationFile] = useState("");
    const recovering = destinationFile !== "" && operationRequestOutcomeUnknown(error);
    const editingDisabled = busy || recovering;
    const changeSelection = (next: Set<string>) => {
        setConfirmed(false);
        setPreview(undefined);
        setError(undefined);
        setSelected(next);
    };
    useEffect(() => {
        if (!selected.size) return;
        let active = true;
        const timer = window.setTimeout(() => {
            client.repositoryListPreviewExport(includeIntrinsic, repositoryIds).then(
                result => { if (active) setPreview(result); },
                caught => { if (active) setError(safeError(caught)); }
            );
        }, 100);
        return () => { active = false; window.clearTimeout(timer); };
    }, [client, selected, refresh]);
    const save = async () => {
        if (!preview || !confirmed || pending.current || saved) return;
        pending.current = true; setBusy(true); setError(undefined);
        try {
            const path = recovering ? destinationFile : await client.selectRepositoryListFile("save", destinationFile);
            if (!current() || path === undefined) return;
            setDestinationFile(path);
            const result = await client.repositoryListExportFile(path, preview.fingerprint, confirmed, includeIntrinsic, repositoryIds);
            if (current()) setSaved(result);
        } catch (caught) {
            if (current()) {
                const failure = writeRecoveryError(safeError(caught), recovering);
                setError(failure);
                if (failure.code === "repository_list_changed") {
                    setPreview(undefined);
                    setConfirmed(false);
                }
            }
        } finally { pending.current = false; if (current()) setBusy(false); }
    };
    const openFolder = async () => {
        setError(undefined);
        try { await client.openExportDirectory(destinationFile); }
        catch (caught) { if (current()) setError(safeError(caught)); }
    };
    return <Dialog wide open dismissible={!busy} title={t("Export list")} onClose={onClose} actions={<>
        <DialogCloseButton disabled={busy} variant="text">{t("Close")}</DialogCloseButton>
        {saved ? <Button onClick={() => void openFolder()} type="button">{t("Open containing folder")}</Button> : <>
            {error && (!preview || recovering) ? <Button disabled={editingDisabled} onClick={() => { setError(undefined); setRefresh(refresh + 1); }} type="button" variant="text">{t("Preview again")}</Button> : null}
            <Button disabled={busy || !confirmed || !preview?.exportableCount} onClick={() => void save()} type="button">{t(recovering ? "Retry" : "Export…")}</Button>
        </>}
    </>}>
        {error ? <div role="alert" data-notification-error={error.code}><p>{t(requestErrorMessage((error).code))}</p><code>{(error).code}</code>{error.diagnosticId === undefined ? null : <p><code>{error.diagnosticId}</code></p>}</div> : null}
        {saved ? <div data-notification-result="repositoryListExportFile">
            <p>{t("Saved {count} repositories ({bytes} bytes).", { count: saved.exportedCount, bytes: saved.byteCount })}</p>
            <PathField label={t("Destination file")} readOnly value={destinationFile} />
        </div> : <>
            <div className="repository-export-actions">
                <strong>{t("{count} selected", { count: selected.size })}</strong>
                <Button type="button" variant="text" disabled={editingDisabled || selected.size === rows.length} onClick={() => changeSelection(new Set(rows.map(row => row.id)))}>{t("Select all repositories")}</Button>
                <Button type="button" variant="text" disabled={editingDisabled || !selected.size} onClick={() => changeSelection(new Set())}>{t("Clear selection")}</Button>
            </div>
            <ScrollArea className="repository-list-entries">
                {rows.map(({ id, repo, intrinsic }) => {
                    const source = repo.source.kind === "local" ? t("Local repository") : repo.source.url;
                    const name = repositoryDisplayName(repo, locale, source);
                    return <div className="repository-export-row" key={id}>
                        <Checkbox checked={selected.has(id)} disabled={editingDisabled} label={name} onChange={checked => {
                            const next = new Set(selected);
                            if (checked) next.add(id); else next.delete(id);
                            changeSelection(next);
                        }} />
                        {intrinsic ? <strong>{t("Intrinsic repository")}</strong> : null}
                        <small>{name === source ? id : source}</small>
                    </div>;
                })}
            </ScrollArea>
            {preview ? <p>{t("{count} repositories can be exported · {bytes} bytes", { count: preview.exportableCount, bytes: preview.byteCount })}</p> : null}
            {preview && preview.exportableCount < selected.size ? <p>{t("Only the first selected repository for each source is exported.")}</p> : null}
            <p>{t("Includes repository sources, display names, order, enabled states and package switches.")}</p>
            <p>{t("Choose a new file. Existing files cannot be overwritten.")}</p>
            {recovering ? <PathField label={t("Destination file")} readOnly value={destinationFile} /> : null}
            <Checkbox checked={confirmed} disabled={editingDisabled || !preview?.exportableCount} label={t("I understand this file may contain plaintext credentials and will keep it private.")} onChange={setConfirmed} />
        </>}
        {busy || (!saved && !error && selected.size > 0 && !preview) ? <Progress label={t("Repository list progress")} /> : null}
    </Dialog>;
}
