import { displayPath } from "./display-path";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { RepositoryListImportItem, RepositoryListImportPreview, RepositoryListImportPreviewParams, RepositoryListInspection, RepositoryListPreview, RepositoryListExportResult, RepositoryListFormat, RpcError } from "@alcomd/sdk";
import type { GuiRpcClient } from "./rpc";
import { RegisterRepositoryPanel, useActionScope } from "./CoreActions";
import { Button, Checkbox, Dialog, DialogCloseButton, MenuItem, PathField, Progress, TextField, useDialogActive } from "./Material";
import { FilePicker } from "./FilePicker";
import { SplitButton } from "./SplitButton";
import { UtilityActionDialog } from "./UtilityActionDialog";
import { ScrollArea } from "./ScrollArea";
import { useTranslation } from "./i18n";
import { useCoreEvents } from "./core-events-ui";
import { capabilities, capabilityUnavailableTitle, useCapability } from "./capabilities";
import { normalizeRequestError, requestErrorMessage } from "./request-errors";
import "./RepositoryListDialog.css";

export function RepositoryToolbar({ client, onChanged }: { client: GuiRpcClient; onChanged(): void }) {
    const { t } = useTranslation();
    const manage = useCapability(capabilities.repositoriesRegistry);
    const files = useCapability(capabilities.repositoriesListFiles);
    const importAvailable = useCapability(capabilities.repositoriesListImport);
    const [dialog, setDialog] = useState<"add" | "import" | "export" | "export-legacy">();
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
            <MenuItem disabled={!files} label={t("Compatibility export (.txt)")} onClick={() => setDialog("export-legacy")} title={capabilityUnavailableTitle(files, capabilities.repositoriesListFiles, t)} />
            <MenuItem disabled={!files} label={t("Export list")} onClick={() => setDialog("export")} title={capabilityUnavailableTitle(files, capabilities.repositoriesListFiles, t)} />
        </SplitButton>
        {dialog === "add" ? <UtilityActionDialog title={t("Add repository")} onClose={close}><RegisterRepositoryPanel client={client} onChanged={onChanged} /></UtilityActionDialog> : null}
        {dialog === "import" ? <ImportRepositoryList client={client} onChanged={onChanged} onClose={close} /> : null}
        {dialog === "export" || dialog === "export-legacy" ? <ExportRepositoryList client={client} format={dialog === "export-legacy" ? "legacy" : "native"} onClose={close} /> : null}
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
    const unacknowledgedImport = useRef<string | undefined>(undefined);
    const reviewHeading = useRef<HTMLParagraphElement>(null);
    useEffect(() => () => {
        cancelRead.current = true;
        if (activeImport.current !== undefined) void client.repositoryListCancelRegistration(activeImport.current).catch(() => {});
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
        setPath(selectedPath);
        setPreview(undefined);
        setImportPreview(undefined);
        setResults(undefined);
        setFinished(false);
        begin("reading");
        try {
            const inspection = await client.repositoryListInspectFile(selectedPath);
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
        const key = crypto.randomUUID();
        const params = previewParams(key);
        if (params === undefined) return;
        begin("preparing");
        activeImport.current = key;
        try {
            const prepared = await client.repositoryListPreviewImport({ ...params, ...(previousPreviewId === undefined ? {} : { previousPreviewId }) });
            if (current()) setImportPreview(prepared);
        } catch (caught) {
            if (current()) {
                const failure = normalizeRequestError(caught);
                setError(failure);
                if (failure.code === "repository_list_changed") {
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
        const params = previewParams(crypto.randomUUID());
        if (params === undefined || !current()) return [];
        const page = await client.repositoryListPreviewImport({ ...params, previousPreviewId: preparedPreviewId, packageLine: line, packageOffset: offset });
        if (page.previewId !== preparedPreviewId || page.items.length !== 1 || page.items[0]?.line !== line || !page.items[0].packages?.length) {
            throw { code: "repository_list_changed" };
        }
        return page.items[0].packages;
    };
    const register = async () => {
        if (!current() || pending.current || finished || !importPreview || readyCount === 0) return;
        begin("adding");
        const key = unacknowledgedImport.current ?? crypto.randomUUID();
        unacknowledgedImport.current = undefined;
        activeImport.current = key;
        let expired = false;
        try {
            const { items } = await client.repositoryListImportFile({ previewId: importPreview.previewId, idempotencyKey: key });
            if (current()) setResults(items);
        } catch (caught) {
            const failure = normalizeRequestError(caught);
            if (failure.code === "daemon_unavailable" || failure.code === "internal_error") {
                unacknowledgedImport.current = key;
            }
            expired = failure.code === "repository_list_changed";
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
            const { stopped } = await client.repositoryListCancelRegistration(key);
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
    const actions = busyAction === "preparing" ? <DialogCloseButton variant="text">{t("Cancel")}</DialogCloseButton>
        : busy ? <Button disabled={stopping} onClick={() => void stop()} type="button" variant="text">{busyAction === "adding" ? t("Stop import") : t("Stop after current request")}</Button>
        : finished ? <DialogCloseButton variant="text">{t("Close")}</DialogCloseButton>
        : importPreview ? <>
            <CommitRepositoryImport disabled={readyCount === 0} onConfirm={() => void register()} label={retryImport ? t("Retry") : t(native ? "Apply {count} repository configurations" : "Add {count} repositories", { count: readyCount })} />
            <DialogCloseButton variant="text">{t("Cancel")}</DialogCloseButton>
            {!retryImport && failedPreparation ? <Button onClick={() => void prepare(importPreview.previewId)} type="button" variant="text">{t("Retry failed repositories")}</Button> : null}
        </>
        : inspection ? <>
            <Button onClick={() => setPreview(undefined)} type="button" variant="text">{t("Back")}</Button>
            <Button disabled={candidateCount === 0} onClick={() => void prepare()} type="button">{t("Continue")}</Button>
        </> : <>
            <DialogCloseButton disabled={choosing} variant="text">{t("Cancel")}</DialogCloseButton>
            <Button disabled={choosing || path.trim() === ""} onClick={() => void read(path)} type="button">{t("Confirm")}</Button>
        </>;
    return <Dialog wide={inspection !== undefined} open dismissible={(!busy || busyAction === "preparing") && !choosing} title={t("Import list")} onClose={onClose} actions={actions}>
        {inspection ? null : <>
            <p>{t("Import an ALCOMD repository configuration file or a legacy text list. Configuration files also restore names, ordering and package switches. Other repositories are kept.")}</p>
            {initialPath === undefined
                ? <FilePicker client={client} kind="file" choosePath={() => client.selectRepositoryListFile("open", undefined, path)} disabled={busy}
                    label={t("Repository list file")} value={path} onChoosingChange={setChoosing}
                    onPathChange={(next) => { setPath(next); setError(undefined); }} />
                : <PathField label={t("Repository list file")} value={path} readOnly />}
        </>}
        {error ? <div role="alert" data-notification-error={error.code}><p>{t(requestErrorMessage(error.code))}</p><code>{error.code}</code>{error.diagnosticId === undefined ? null : <p><code>{error.diagnosticId}</code></p>}</div> : null}
        {inspection ? <>
            {native && importPreview === undefined ? <Checkbox checked={overwriteExisting} disabled={busy} label={t("Overwrite existing repository configuration")} onChange={setOverwriteExisting} /> : null}
            {importPreview === undefined ? <p>{native ? t(overwriteExisting ? "{count} repository configurations will be applied. Repositories absent from the file are kept." : "{count} new repositories will be added. Existing repository configuration is kept.", {count: candidateCount}) : t("{count} entries · {ignored} blank or comment lines", { count: entries.length, ignored: inspection.ignoredLines })}</p>
                : !finished && !retryImport ? <p ref={reviewHeading} tabIndex={-1}>{t("Review the repositories and packages before importing.")}</p> : null}
            {results === undefined ? null : <div aria-live="polite" data-notification-result="repositoryListImportFile repositoryRegister">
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
        {busy ? <div className="repository-list-progress" aria-live="polite"><Progress label={t("Repository list progress")} /><span>{busyAction === "reading" ? t("Loading…") : busyAction === "preparing" ? t("Downloading repository previews…") : stopping ? t("Stopping import…") : t("Adding repositories…")}</span></div> : null}
    </Dialog>;
}

function ExportRepositoryList({ client, format, onClose }: { client: GuiRpcClient; format: RepositoryListFormat; onClose(): void }) {
    const { t } = useTranslation();
    const current = useActionScope(client);
    const [preview, setPreview] = useState<RepositoryListPreview>();
    const [confirmed, setConfirmed] = useState(false);
    const [busy, setBusy] = useState(false);
    const pending = useRef(false);
    const [error, setError] = useState<RpcError>();
    const [saved, setSaved] = useState<RepositoryListExportResult>();
    const [fileName, setFileName] = useState(format === "native" ? "repositories.alcomdrepositories" : "repositories.txt");
    const [destinationFile, setDestinationFile] = useState("");
    const nameValid = fileName.length > 0 && fileName.length <= 255 && !/[\\/:*?"<>|\u0000-\u001f]/.test(fileName) && !/[. ]$/.test(fileName);
    const load = async () => {
        if (pending.current) return;
        pending.current = true; setBusy(true); setError(undefined); setPreview(undefined); setSaved(undefined); setConfirmed(false);
        try { const result = await client.repositoryListPreviewExport(format); if (current()) setPreview(result); }
        catch (caught) { if (current()) setError(safeError(caught)); }
        finally { pending.current = false; if (current()) setBusy(false); }
    };
    useEffect(() => { void load(); }, [client, format]);
    const save = async () => {
        if (!preview || !confirmed || pending.current || saved || !nameValid) return;
        pending.current = true; setBusy(true); setError(undefined);
        try {
            const path = await client.selectRepositoryListFile("save", fileName, destinationFile);
            if (!current() || path === undefined) return;
            setDestinationFile(path);
            const result = await client.repositoryListExportFile(path, preview.fingerprint, format);
            if (current()) setSaved(result);
        } catch (caught) { if (current()) { const failure = safeError(caught); setError(failure); if (failure.code === "repository_list_changed") { setPreview(undefined); setConfirmed(false); } } }
        finally { pending.current = false; if (current()) setBusy(false); }
    };
    const reasonText = { local_source: "Local source cannot be represented by this URL list.", authentication_not_supported: "Authentication settings cannot be represented by this URL list.", unsupported_source: "This source cannot be represented by this URL list." };
    return <Dialog wide open dismissible={!busy} title={t(format === "native" ? "Export list" : "Compatibility export (.txt)")} onClose={onClose} actions={<><DialogCloseButton disabled={busy} variant="text">{t("Close")}</DialogCloseButton><Button disabled={busy} onClick={() => void load()} type="button" variant="text">{t("Preview again")}</Button>{saved ? null : <Button disabled={busy || !confirmed || !preview || preview.exportableCount === 0 || !nameValid} onClick={() => void save()} type="button">{t("Save new list file")}</Button>}</>}>
        {error ? <div role="alert" data-notification-error={error.code}><p>{t(requestErrorMessage((error).code))}</p><code>{(error).code}</code>{error.diagnosticId === undefined ? null : <p><code>{error.diagnosticId}</code></p>}</div> : null}
        {preview ? <>
            <p>{t(format === "native" ? "Includes repository sources, display names, order, enabled states and package switches." : "Compatible text export includes repository addresses and authentication. Names and switches are not included.")}</p>
            <p>{t("{count} repositories can be exported · {excluded} excluded · {bytes} bytes", { count: preview.exportableCount, excluded: preview.excluded.length, bytes: preview.byteCount })}</p>
            <div>{t("This file can contain repository credentials in plain text, including authentication headers. Keep it private.")}</div>
            {preview.excluded.length ? <ScrollArea className="repository-list-entries"><ul className="repository-list-items">{preview.excluded.map((entry) => <li key={entry.repositoryId}><code>{entry.repositoryId}</code><span>{t(reasonText[entry.reason])}</span></li>)}</ul></ScrollArea> : null}
            <p>{t("Only a new file can be created. Existing files are preserved; choose a different name if the destination exists.")}</p>
            {!saved ? <><TextField disabled={busy} error={!nameValid} errorText={!nameValid ? t("Enter a file name without path separators or reserved characters.") : undefined} id="repository-list-file-name" label={t("New list file name")} maxLength={255} onInput={(value) => { setFileName(value); setError(undefined); }} value={fileName} /><p>{t("Choose the destination folder. A new file with this name will be created there.")}</p></> : null}
            {!saved ? <Checkbox checked={confirmed} disabled={busy} label={t("I have reviewed the export scope and understand the file can contain credentials.")} onChange={setConfirmed} /> : <div data-notification-result="repositoryListExportFile"><p>{t("Saved {count} repositories ({bytes} bytes).", { count: saved.exportedCount, bytes: saved.byteCount })}</p><code>{saved.sha256}</code></div>}
        </> : null}
        {busy ? <Progress label={t("Repository list progress")} /> : null}
    </Dialog>;
}
