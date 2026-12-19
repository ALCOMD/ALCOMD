import { compareOperation } from "./core-events";
import { useGuiWrite } from "./gui-write-attempt";
import { extensionTaskResult } from "@alcomd/sdk";
import type { BackupCreateDefaultsResult, BackupCreateParams } from "@alcomd/sdk";
import { operationRequestOutcomeUnknown, requestErrorMessage, writeRecoveryError } from "./request-errors";
import { useCoreEvents } from "./core-events-ui";
import { Translated, useTranslation } from "./i18n";
import type { ExtensionRecord, RepositoryCredentials, RpcError } from "@alcomd/sdk";
import { queryCandidates } from "./package-candidates";
import { useUtilityDialogComplete, useUtilityDialogBusy, useUtilityDialogClose, UtilityActionDialog, UtilityDialogCancel } from "./UtilityActionDialog";
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";

import type {
    ExtensionPlan,
    Operation,
    PackagePlan,
    PackageMutation,
    PackageSourceSelector,
    ProjectSnapshot,
    ProjectUnityLaunchConfigResult,
    ProjectUnityMigrationPlan,
    RepositorySnapshot,
    UnityLaunchOptionsResult
} from "./core-models";
import type { GuiRpcClient } from "./rpc";
import { cancelIcon, closeIcon, editIcon, moreVertIcon } from "@alcomd/ui/icons";
import { DialogCloseButton, LoadingButton, Button, Checkbox, Dialog as MaterialDialog, Icon, IconButton, PathField, Progress, Select, TextField, useDialogActive, type DialogOrigin, restoreDialogFocus } from "./Material";
import { LoadingState, useDelayedPending } from "./LoadingState";
import { useProjectUnityLaunch, useUnityWindowAction, type ProjectUnityLaunchAction } from "./ProjectUnityLaunch";
import { capabilities, capabilityUnavailableTitle, useCapability } from "./capabilities";
import { childPath, displayPath, displayChildPath } from "./display-path";
import { backupCompressionOptions } from "./backup-compression";
import { isIntrinsicRepository, repositoryDefaultName, repositoryDisplayName } from "./repository-display";
import { localizedDisplayText } from "./localized-display";
import type { RepositoryLinkDraft } from "./repository-link";
import { UnityArgumentsEditor } from "./UnityArgumentsEditor";
import { ExtensionReview } from "./ExtensionReview";

interface ActionProps {
    client: GuiRpcClient;
    onChanged?(): void;
}

interface FeedbackState {
    busy: boolean;
    error?: RpcError;
    operationId?: string;
}

const INITIAL_FEEDBACK: FeedbackState = { busy: false };

interface RepositoryAuthenticationDraft {
    headers: Array<{ name: string; value: string }>;
}

const EMPTY_REPOSITORY_AUTH: RepositoryAuthenticationDraft = { headers: [] };

function repositoryCredentials(draft: RepositoryAuthenticationDraft): RepositoryCredentials | undefined {
    if (draft.headers.length === 0) return undefined;
    return {
        headers: Object.fromEntries(draft.headers.map(({ name, value }) => [name.trim(), value])),
    };
}

function hasDuplicateRepositoryHeaderNames(draft: RepositoryAuthenticationDraft): boolean {
    const names = draft.headers.map(({ name }) => name.trim().toLowerCase()).filter(Boolean);
    return new Set(names).size !== names.length;
}

function readyRepositoryHeaders(draft: RepositoryAuthenticationDraft): boolean {
    return !hasDuplicateRepositoryHeaderNames(draft)
        && draft.headers.every(({ name, value }) => name.trim() !== "" && value !== "");
}

function RepositoryAuthenticationFields({ draft, onChange, disabled }: {
    draft: RepositoryAuthenticationDraft;
    onChange(value: RepositoryAuthenticationDraft): void;
    disabled: boolean;
}) {
    const { t } = useTranslation();
    return <>
        {draft.headers.map((header, index) => <div key={index} className="form-row">
            <TextField disabled={disabled} label={t("Header name")} value={header.name} maxLength={128} required
                onInput={(name) => onChange({ ...draft, headers: draft.headers.map((row, i) => i === index ? { ...row, name } : row) })} />
            <TextField disabled={disabled} label={t("Header value")} value={header.value} maxLength={2048} type="password" required
                onInput={(value) => onChange({ ...draft, headers: draft.headers.map((row, i) => i === index ? { ...row, value } : row) })} />
            <IconButton disabled={disabled} label={t("Remove request header")} type="button"
                onClick={() => onChange({ ...draft, headers: draft.headers.filter((_, i) => i !== index) })}><Icon asset={closeIcon} /></IconButton>
        </div>)}
        {hasDuplicateRepositoryHeaderNames(draft) ? <p role="alert">{t("Request header names must be unique, regardless of case.")}</p> : null}
        <Button disabled={disabled || draft.headers.length >= 16} type="button" variant="text"
            onClick={() => onChange({ ...draft, headers: [...draft.headers, { name: "", value: "" }] })}>{t("Add request header")}</Button>
    </>;
}

export function RegisterRepositoryPanel({ client, onChanged, initial }: ActionProps & { initial?: RepositoryLinkDraft }) {
    const { t, locale } = useTranslation();

    const close = useUtilityDialogClose();
    const current = useActionScope(client);
    const available = useCapability(capabilities.repositoriesRegistry);
    const [kind, setKind] = useState<"remote" | "local">("remote");
    const [value, setValue] = useState(initial?.url ?? "");
    const [authentication, setAuthentication] = useState<RepositoryAuthenticationDraft>(() => initial
        ? { headers: initial.headers } : EMPTY_REPOSITORY_AUTH);
    const [preview, setPreview] = useState<RepositorySnapshot & {previewId?: string}>();
    const description = preview && localizedDisplayText(preview, "description", locale);
    const writeRequest = useGuiWrite(client, preview, authentication);
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    useUtilityDialogBusy(feedback.busy);
    const pending = useRef(false);
    const source = () => kind === "remote" ? { kind, url: value } as const : { kind, path: value } as const;
    const inspect = async (event: FormEvent) => {
        event.preventDefault();
        if (pending.current || !available || !readyRepositoryHeaders(authentication)) return;
        pending.current = true;
         setFeedback({ busy: true });
        try {
            const selected = source();
            const result = await client.repositoriesInspect(selected,
                selected.kind === "remote" ? repositoryCredentials(authentication) : undefined);
            if (current()) { setPreview({...result.repository,previewId:result.previewId}); setFeedback({ busy: false }); }
        }
        catch (caught: unknown) { if (current()) setFeedback({ busy: false, error: safeError(caught) }); }
        finally { pending.current = false; }
    };
    const register = async () => {
        if (pending.current || !available || !preview?.previewId) return;
        pending.current = true;
        setFeedback({ busy: true });
        try {
            await writeRequest("repositoryRegister", preview.previewId);
            if (!current()) return;
            setPreview(undefined); setValue(""); setAuthentication(EMPTY_REPOSITORY_AUTH);
            setFeedback(INITIAL_FEEDBACK);  close(); onChanged?.();
        } catch (caught: unknown) { if (current()) setFeedback({ busy: false, error: safeError(caught) }); }
        finally { pending.current = false; }
    };
    const chooseFile = async () => {
        if (pending.current) return;
        pending.current = true;
        setFeedback({ busy: true });
        try {
            const selected = await client.selectFile("repositoryManifest", value);
            if (current()) {
                if (selected !== undefined) setValue(selected);
                setFeedback(INITIAL_FEEDBACK);
            }
        } catch (caught) { if (current()) setFeedback({ busy: false, error: safeError(caught) }); }
        finally { pending.current = false; }
    };
    const fieldError = preview === undefined && feedback.error !== undefined && ["repository_source_invalid", "repository_document_invalid", "invalid_params"].includes(feedback.error.code) ? feedback.error : undefined;
    const error = feedback.error === undefined || fieldError !== undefined ? null : <div role="alert" data-notification-error={feedback.error.code}><p>{t(requestErrorMessage((feedback.error).code))}</p><code>{(feedback.error).code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}</div>;
    return <ActionSection title={t("Add repository")}>
        {preview === undefined ? <form data-notification-error={fieldError?.code} onSubmit={(event) => void inspect(event)}>
            <Select disabled={feedback.busy} id="repository-kind" label={t("Source type")} onChange={(next) => { setKind(next as "remote" | "local"); setAuthentication(EMPTY_REPOSITORY_AUTH); setFeedback(INITIAL_FEEDBACK); }} options={[{ label: t("Remote URL"), value: "remote" }, { label: t("Local manifest"), value: "local" }]} value={kind} />
            {kind === "remote" ? <TextField disabled={feedback.busy} error={fieldError !== undefined} errorText={fieldError === undefined ? undefined : t("Check the repository URL or manifest path.")} id="repository-source" label={t("Repository URL")} maxLength={2048} onInput={(next) => { setValue(next); setFeedback(INITIAL_FEEDBACK); }} required type="url" value={value} />
                : <div className="project-target-picker">
                    <PathField disabled={feedback.busy} error={fieldError !== undefined} errorText={fieldError === undefined ? undefined : t("Check the repository URL or manifest path.")} id="repository-source" label={t("Local manifest path")} maxLength={2048} onInput={(next) => { setValue(next); setFeedback(INITIAL_FEEDBACK); }} required value={value} />
                    <Button disabled={feedback.busy} onClick={() => void chooseFile()} type="button" variant="tonal">{t("Select")}</Button>
                </div>}
            {kind === "remote" ? <RepositoryAuthenticationFields draft={authentication} disabled={feedback.busy} onChange={setAuthentication} /> : null}
            {error}
            <div className="dialog-actions"><UtilityDialogCancel disabled={feedback.busy} /><Button disabled={!available || feedback.busy || value.trim().length === 0 || !readyRepositoryHeaders(authentication)} title={capabilityUnavailableTitle(available, capabilities.repositoriesRegistry, t)} type="submit">{t("Review repository")}</Button></div>
        </form> : <>
            <dl className="dialog-summary"><div><dt>{t("Name")}</dt><dd lang="">{localizedDisplayText(preview, "name", locale) ?? t("Unnamed repository")}</dd></div><div><dt>{t("Source")}</dt><dd>{preview.source.kind === "remote" ? preview.source.url : displayPath(preview.source.path)}</dd></div></dl>
            {description === undefined ? null : <p lang="">{description}</p>}
            {authentication.headers.length > 0 ? <p>{t("Uses authentication")}</p> : null}
            {preview.issues.length === 0 ? null : <div>{t("This repository has {count} reported issues.", { count: preview.issues.length })}</div>}
            {error}
            <div className="dialog-actions"><UtilityDialogCancel disabled={feedback.busy} /><Button disabled={feedback.busy} onClick={() => { setPreview(undefined); setFeedback(INITIAL_FEEDBACK); }} type="button" variant="text">{t("Back")}</Button><Button disabled={!available || !preview.previewId || feedback.busy} onClick={() => void register()} type="button">{t("Add repository")}</Button></div>
        </>}
    </ActionSection>;
}

export type RepositoryAction = "manage" | "remove";

export function RepositoryActionButtons({ repository, onSelect }: {
    repository: RepositorySnapshot;
    onSelect(action: RepositoryAction, trigger: HTMLElement): void;
}) {
    const { t } = useTranslation();
    const available = useCapability(capabilities.repositoriesRegistry);
    const ready = repository.repositoryId !== undefined && repository.revision !== undefined;
    return <div className="repository-row-actions">
        <IconButton disabled={isIntrinsicRepository(repository) || !available || !ready} label={t("Manage repository")} onClick={(event) => onSelect("manage", event.currentTarget)} title={t("Manage repository")} type="button"><Icon asset={editIcon} /></IconButton>
        <IconButton className="material-button--danger" disabled={repository.actions?.canRemove !== true || !available || !ready} label={t("Remove")} onClick={(event) => onSelect("remove", event.currentTarget)} title={t("Remove repository")} type="button"><Icon asset={cancelIcon} /></IconButton>
    </div>;
}

export function RepositoryActions({ client, onChanged, repository }: ActionProps & { repository: RepositorySnapshot }) {
    const [selection, setSelection] = useState<{ action: RepositoryAction; trigger: HTMLElement; repository: RepositorySnapshot }>();
    return <>
        <RepositoryActionButtons repository={repository} onSelect={(action, trigger) => setSelection({ action, trigger, repository })} />
        {selection === undefined ? null : <RepositoryActionDialog client={client} onChanged={onChanged} repository={selection.repository}
            action={selection.action} onClose={() => {
                setSelection(undefined);
                restoreDialogFocus(selection.trigger);
            }} />}
    </>;
}

export function RepositoryActionDialog({ action, client, onChanged, onClose, repository }: ActionProps & {
    action: RepositoryAction;
    onClose(removed: boolean): void;
    repository: RepositorySnapshot;
}) {
    const { t, locale } = useTranslation();

    const [open, setOpen] = useState(true);
    const current = useActionScope(client, open);
    const available = useCapability(capabilities.repositoriesRegistry);
    const removed = useRef(false);
    const [name, setName] = useState(repository.displayName ?? "");
    const [authentication, setAuthentication] = useState(EMPTY_REPOSITORY_AUTH);
    const writeRequest = useGuiWrite(client, open, authentication);
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const pending = useRef<"remove" | "credentials" | "name" | undefined>(undefined);
    const ready = repository.repositoryId !== undefined && repository.revision !== undefined;
    const canRemove = repository.actions?.canRemove === true;
    const canEdit = !isIntrinsicRepository(repository);
    const canEditAuthentication = repository.actions?.canEditAuthentication === true;
    const savingSettings = feedback.busy && (pending.current === "credentials" || pending.current === "name");
    const saveName = async () => {
        if (!canEdit || !available || pending.current || repository.repositoryId === undefined
            || repository.revision === undefined || name === (repository.displayName ?? "")) return;
        pending.current = "name";
        setFeedback({ busy: true });
        try {
            await writeRequest("repositorySetDisplayName", repository.repositoryId, repository.revision, name || null);
            if (current()) { setOpen(false); onChanged?.(); }
        } catch (caught: unknown) {
            if (current()) {
                const error = safeError(caught);
                setFeedback({ busy: false, error });
                if (error.code === "revision_conflict") onChanged?.();
            }
        } finally { pending.current = undefined; }
    };
    const changeAuthentication = async (clear: boolean) => {
        if (!ready || !available || pending.current || !canEditAuthentication
            || (!clear && (authentication.headers.length === 0 || !readyRepositoryHeaders(authentication)))) return;
        pending.current = "credentials";
        setFeedback({ busy: true });
        try {
            const credentials = clear ? null : repositoryCredentials(authentication);
            if (credentials === undefined) return;
            await writeRequest("repositorySetCredentials", repository.repositoryId!, repository.revision!, credentials);
            if (current()) { setOpen(false); onChanged?.(); }
        } catch (caught: unknown) {
            if (current()) setFeedback({ busy: false, error: safeError(caught) });
        } finally { pending.current = undefined; }
    };
    const remove = async () => {
        if (!ready || !available || pending.current || !canRemove) return;
        pending.current = "remove";
        setFeedback({ busy: true });
        try {
            await writeRequest("repositoryUnregister", repository.repositoryId!, repository.revision!);
            if (!current()) return;
            removed.current = true;
            setOpen(false); onChanged?.();
        } catch (caught: unknown) {
            if (!current()) return;
            const error = safeError(caught);
            setFeedback({ busy: false, error });
        }
        finally { pending.current = undefined; }
    };
    return action === "manage" ? <MaterialDialog open={open} title={t("Manage repository")} dismissible={!savingSettings} onClose={() => onClose(false)}>
            <form onSubmit={(event) => { event.preventDefault(); void saveName(); }}>
                <TextField disabled={feedback.busy} label={t("Display name")}
                    onInput={(value) => setName(value)}
                    placeholder={repositoryDefaultName(repository, locale, t("Repository"))}
                    supportingText={t("Leave blank to use the default name.")} value={name} />
                <Button disabled={feedback.busy || name === (repository.displayName ?? "")} type="submit">{t("Save name")}</Button>
            </form>
            {canEditAuthentication ? <>
                <h3>{t("Repository authentication")}</h3>
                {repository.credentialsConfigured ? <p>{t("Uses authentication")}</p> : null}
                <RepositoryAuthenticationFields draft={authentication} disabled={feedback.busy} onChange={setAuthentication} />
            </> : null}
            <MutationFeedback client={client} feedback={feedback} />
            <div className="dialog-actions">
                {canEditAuthentication && repository.credentialsConfigured ? <Button disabled={feedback.busy} onClick={() => void changeAuthentication(true)}
                    type="button" variant="text">{t("Clear authentication")}</Button> : null}
                <DialogCloseButton disabled={savingSettings} variant="text">{t("Close")}</DialogCloseButton>
                {canEditAuthentication ? <Button disabled={feedback.busy || authentication.headers.length === 0 || !readyRepositoryHeaders(authentication)}
                    onClick={() => void changeAuthentication(false)} type="button">{t("Save")}</Button> : null}
            </div>
        </MaterialDialog> : <MaterialDialog open={open} title={t("Remove this repository?")} dismissible={!feedback.busy} onClose={() => onClose(removed.current)}>
            <p><Translated message="Remove {name} from your sources?" values={{ name: <strong lang="">{repositoryDisplayName(repository, locale, t("this repository"))}</strong> }} /></p><p>{t("Packages already installed in projects stay installed.")}</p>
            <MutationFeedback client={client} feedback={feedback} />
            <div className="dialog-actions"><DialogCloseButton disabled={feedback.busy} variant="text">{t("Cancel")}</DialogCloseButton><Button className="material-button--danger" disabled={feedback.busy || !available} onClick={() => void remove()} type="button">{t("Remove repository")}</Button></div>
        </MaterialDialog>;
}

export interface PackageActionSelection {
    action: "install" | "remove" | "upgrade" | "downgrade" | "resolve" | "reinstall" | "reinstall-all" | "bulk-candidates";
    key: number;
    origin: DialogOrigin;
    packageId: string;
    source?: PackageSourceSelector;
    version?: string;
    includePrerelease?: boolean;
    allowUnityIncompatible?: boolean;
    intents?: import("./core-models").PackageBulkIntent[];
    packageIds?: string[];
    reinstallSources?: Array<{ packageId: string; source: PackageSourceSelector }>;
    candidateSnapshot?: string;
}

export function PackageActions({ client, project, packageNames, onChanged, selection, onEvidenceStale, onBusyChanged, returnFocusReady }: ActionProps & { project: ProjectSnapshot; packageNames: ReadonlyMap<string, string>; selection?: PackageActionSelection; onEvidenceStale?(): void; onBusyChanged?(busy: boolean): void; returnFocusReady: boolean }) {
    const { t, locale } = useTranslation();
    const packageName = (packageId: string) => packageNames.get(packageId)?.trim() || packageId;
    const canApply = useCapability(capabilities.packagesApply);
    const canPlan = useCapability(capabilities.packagesPlan);
    const [plan, setPlan] = useState<PackagePlan>();
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const [operationFinished, setOperationFinished] = useState(false);
    const [confirmUnity, setConfirmUnity] = useState(false);
    useEffect(() => onBusyChanged?.(confirmUnity || feedback.busy || plan !== undefined || (feedback.operationId !== undefined && !operationFinished)), [confirmUnity, feedback.busy, feedback.operationId, onBusyChanged, operationFinished, plan]);
    const live = useActionScope(client);
    const selectionKey = useRef(selection?.key);
    selectionKey.current = selection?.key;
    const handledSelectionKey = useRef<number | undefined>(undefined);
    const revision = project.contentRevision;
    const projectId = project.projectId;
    const prepareChanges = useCallback(async (action: PackageActionSelection["action"], selectedPackageId: string, selectedVersion = "", selectedSource?: PackageSourceSelector, includePrerelease?: boolean, allowUnityIncompatible = false) => {
        if (revision === undefined || projectId === undefined) return;
        const current = () => live() && selectionKey.current === selection?.key;
        if (!canPlan) {
            setConfirmUnity(false);
            setFeedback({ busy: false, error: { code: "capability_required", message: t("The connected daemon did not negotiate {capability}.", { capability: capabilities.packagesPlan }) } });
            return;
        }
        setPlan(undefined);
        setFeedback({ busy: true });
        setOperationFinished(false);
        try {
            const removalOnly = action === "remove" || (action === "bulk-candidates" && selection?.intents?.length && selection.intents.every((intent) => intent.kind === "remove"));
            if (selection?.candidateSnapshot && !removalOnly) {
                const ids = selection.intents?.map((intent) => intent.packageId) ?? (selectedPackageId ? [selectedPackageId] : undefined);
                const evidence = await queryCandidates(client, { projectId, expectedContentRevision: revision, expectedSnapshot: selection.candidateSnapshot, view: { kind: "summary", ...(ids ? { packageIds: ids } : {}) }, limit: 1 });
                if (!current()) return;
                if (!evidence.catalogComplete) throw { code: "package_catalog_incomplete" };
            }
            let result: PackagePlan;
            if (action === "bulk-candidates") {
                if (!selection?.intents?.length) throw { code: "invalid_input" };
                result = await client.packagePlanBulk({ projectId, expectedContentRevision: revision, intents: selection.intents });
            }
            else if (action === "remove") result = await client.packagePlanRemove({ projectId, expectedContentRevision: revision, packageId: selectedPackageId });
            else if (action === "resolve") result = await client.packagePlanResolve({ projectId, expectedContentRevision: revision, ...(includePrerelease === undefined ? {} : { includePrerelease }) });
            else if (action === "reinstall-all" || action === "reinstall") {
                const sources = selection?.reinstallSources ?? (selectedSource ? [{ packageId: selectedPackageId, source: selectedSource }] : undefined);
                result = await client.packagePlanReinstall({
                    projectId, expectedContentRevision: revision,
                    selection: action === "reinstall-all" ? { kind: "all" } : { kind: "packages", packageIds: selection?.packageIds ?? [selectedPackageId] },
                    ...(sources ? { sources } : {})
                });
            }
            else if (action === "downgrade") result = await client.packagePlanDowngrade({ projectId, expectedContentRevision: revision, packageId: selectedPackageId, version: selectedVersion, ...(allowUnityIncompatible ? { allowUnityIncompatible: true } : {}), ...(selectedSource === undefined ? {} : { source: selectedSource }) });
            else {
                const params = { projectId, expectedContentRevision: revision, packageId: selectedPackageId, ...(includePrerelease === undefined ? {} : { includePrerelease }), ...(allowUnityIncompatible ? { allowUnityIncompatible: true } : {}), ...(selectedVersion.length === 0 ? {} : { versionRange: selectedVersion }), ...(selectedSource === undefined ? {} : { source: selectedSource }) };
                result = action === "upgrade" ? await client.packagePlanUpgrade(params) : await client.packagePlanInstall(params);
            }
            if (!current()) return;
            setPlan(result);
            setConfirmUnity(false);
            setFeedback({ busy: false });
        } catch (caught: unknown) {
            if (!current()) return;
            setConfirmUnity(false);
            if (safeError(caught).code === "package_candidate_evidence_stale") onEvidenceStale?.();
            setFeedback({ busy: false, error: safeError(caught) });
        }
    }, [canPlan, client, projectId, revision, selection, t]);
    useEffect(() => {
        if (selection === undefined) return;
        if (handledSelectionKey.current === selection.key) return;
        handledSelectionKey.current = selection.key;
        setPlan(undefined);
        setFeedback(INITIAL_FEEDBACK);
        setConfirmUnity(selection.allowUnityIncompatible === true);
        if (selection.allowUnityIncompatible) return;
        void prepareChanges(selection.action, selection.packageId, selection.version, selection.source, selection.includePrerelease);
    }, [prepareChanges, selection]);
    const apply = async () => {
        const recovering = operationRequestOutcomeUnknown(feedback.error);
        if (plan === undefined || feedback.busy || (feedback.error !== undefined && !recovering)) return;
        setFeedback({ busy: true });
        try {
            const result = await client.packageApplyPlan({ planId: plan.planId, idempotencyKey: plan.planId });
            setPlan(undefined);
            setFeedback({ busy: false, operationId: result.operationId });
            onChanged?.();
        } catch (caught: unknown) {
            setFeedback({ busy: false, error: writeRecoveryError(safeError(caught), recovering) });
        }
    };
    const closeChanges = () => {
        if (feedback.busy) return;
        setConfirmUnity(false);
        setPlan(undefined);
        setFeedback((current) => ({ ...current, error: undefined }));
    };
    const legacyRemovals = plan?.changeSet.legacyRemovals ?? [];
    const hasChanges = (plan?.changeSet.mutations.length ?? 0) > 0 || legacyRemovals.length > 0;
    const removalOnly = plan !== undefined && plan.changeSet.mutations.length > 0 && plan.changeSet.mutations.every((mutation) => mutation.kind === "remove");
    const changeGroups = (["install", "replace", "remove"] as const)
        .map((kind) => ({ kind, items: (plan?.changeSet.mutations ?? []).filter((item) => item.kind === kind).sort((a, b) => a.packageId.localeCompare(b.packageId)) }))
        .filter((group) => group.items.length > 0);
    const reviewActions = <>
        <DialogCloseButton disabled={feedback.busy} variant="text">{t(hasChanges && feedback.error === undefined ? "Cancel" : "Close")}</DialogCloseButton>
        {hasChanges ? <Button className={removalOnly ? "material-button--danger" : undefined} disabled={!canApply || feedback.busy || (feedback.error !== undefined && !operationRequestOutcomeUnknown(feedback.error))} onClick={() => void apply()} title={capabilityUnavailableTitle(canApply, capabilities.packagesApply, t)} type="button">{t("Apply changes")}</Button> : null}
    </>;
    return (
        <>
            <MaterialDialog actions={confirmUnity ? undefined : reviewActions} dismissible={!feedback.busy} onClose={closeChanges}
                open={confirmUnity || plan !== undefined || feedback.error !== undefined} returnFocus={selection?.origin}
                returnFocusReady={returnFocusReady && feedback.operationId === undefined}
                title={t(confirmUnity ? "Use incompatible version?" : plan === undefined && feedback.error !== undefined ? "Could not prepare package changes" : hasChanges ? "Apply package changes?" : "Packages are up to date")}>
                {confirmUnity ? <>
                    <p>{t("{package} {version} does not support this project's Unity version. Continuing may prevent the project from working correctly.", { package: packageName(selection?.packageId ?? ""), version: selection?.version?.replace(/^=/, "") ?? "" })}</p>
                    <div className="dialog-actions"><DialogCloseButton disabled={feedback.busy} variant="text">{t("Cancel")}</DialogCloseButton>
                        <Button disabled={feedback.busy} onClick={() => {
                            if (selection) void prepareChanges(selection.action, selection.packageId, selection.version, selection.source, selection.includePrerelease, true);
                        }} type="button">{t("Continue with this version")}</Button></div>
                </> : null}
                {plan?.changeSet.duplicatePackages?.map(({ packageId, paths }) => <section className="package-review-notice" key={packageId}>
                    <strong>{t("Duplicate package ID. These folders will be kept.")} {packageId}</strong>
                    <ul>{paths.map((path) => <li key={path}><code>{path}</code></li>)}</ul>
                </section>)}
                {plan === undefined ? null : hasChanges ? (
                    <div className="package-plan-review">
                        <p>{t("Review the changes ALCOMD will make to this project.")}</p>
                        {plan.changeSet.unityCompatibilityOverrides?.map((item) => <p className="package-compatibility-warning package-review-notice" key={item.packageId}>{t("{package} {version} does not support this project's Unity version. Continuing may prevent the project from working correctly.", { package: packageName(item.packageId), version: item.version })}</p>)}
                        {plan.changeSet.removalConflicts?.length ? <p className="package-review-notice">{t("Continuing will leave these installed packages without required dependencies.")}</p> : null}
                        <div className="package-change-groups">{changeGroups.map((group) => <ul className="change-list" key={group.kind}>{group.items.map((mutation) => <li key={mutation.packageId}><PackageChangeDescription mutation={mutation} name={packageName(mutation.packageId)} localPath={plan.changeSet.localReplacements?.find((entry) => entry.packageId === mutation.packageId)?.path} /></li>)}</ul>)}</div>
                        {plan.changeSet.removalConflicts?.length ? <section aria-label={t("Dependency conflicts")} className="package-plan-conflicts">
                            <h3>{t("Dependency conflicts")}</h3>
                            <ul className="package-conflict-list">{plan.changeSet.removalConflicts.map((conflict) => <li key={conflict.packageId}><p><Translated message="These packages still need {package}: {dependents}." values={{ package: <strong title={conflict.packageId}>{packageName(conflict.packageId)}</strong>, dependents: <strong>{new Intl.ListFormat(locale, { type: "conjunction" }).format(conflict.requiredBy.map((required) => packageName(required.packageId)))}</strong> }} /></p></li>)}</ul>
                        </section> : null}
                        {legacyRemovals.length === 0 ? null : <>
                            <p>{t("The following legacy files and folders will be removed.")}</p>
                            <ul className="change-list">{legacyRemovals.map(({ path, packageId }) => (
                                <li key={path}><p><span>{displayPath(path)}</span><small className="package-legacy-owner" title={packageId}>{packageName(packageId)}</small></p></li>
                            ))}</ul>
                        </>}
                    </div>
                ) : (
                    <div className="package-plan-review"><p>{t("No package changes are required for this project.")}</p></div>
                )}
                {feedback.error === undefined ? null : <div role="alert" data-notification-error={feedback.error.code}><p>{t(packageErrorMessage(feedback.error))}</p><code>{feedback.error.code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}</div>}
            </MaterialDialog>
            {feedback.operationId === undefined ? null : <OperationFollow background client={client} operationId={feedback.operationId} onTerminal={() => { setOperationFinished(true); onChanged?.(); }} />}
        </>
    );
}

function PackageChangeDescription({ mutation, name, localPath }: { mutation: PackageMutation; name: string; localPath: string | undefined }) {
    const { t } = useTranslation();
    if (localPath !== undefined && mutation.source?.kind === "repository") return <div className="package-review-notice">
        <strong>{t("Replace local package with the same ID")}</strong>
        <p>{mutation.packageId} {mutation.fromVersion} → {mutation.toVersion}</p>
        <p>{t("Repository")} <code>{mutation.source.repositoryId}</code></p>
        <p>{t("Folder to remove")} <code>{localPath}</code></p>
    </div>;
    const values = { package: <strong className="package-change-name" title={mutation.packageId}>{name}</strong> };
    if (mutation.kind === "remove") return <p><Translated message="Remove {package}." values={values} /></p>;
    if (mutation.toVersion == null) return <p><Translated message="Change {package}." values={values} /></p>;
    if (mutation.fromVersion == null) return <p><Translated message="Install {package} ({version})." values={{ ...values, version: mutation.toVersion }} /></p>;
    if (mutation.fromVersion === mutation.toVersion) return <p><Translated message="Reinstall {package} ({version})." values={{ ...values, version: mutation.toVersion }} /></p>;
    return <p><Translated message="Change {package}: {versions}." values={{ ...values, versions: `${mutation.fromVersion} → ${mutation.toVersion}` }} /></p>;
}

export function ProjectLaunchArgumentsDialog({ client, launchConfig, onChanged, onClose, projectId }: ActionProps & { launchConfig?: ProjectUnityLaunchConfigResult; onClose(): void; projectId: string }) {
    const { t } = useTranslation();
    const canManage = useCapability(capabilities.unityManage);
    const [open, setOpen] = useState(true);
    const initialConfig = useRef(launchConfig).current;
    const [snapshot, setSnapshot] = useState<ProjectUnityLaunchConfigResult>();
    const [arguments_, setArguments] = useState<string[]>([]);
    const [inherit, setInherit] = useState(true);
    const writeRequest = useGuiWrite(client, arguments_, inherit);
    const [conflict, setConflict] = useState(false);
    const [unknown, setUnknown] = useState(false);
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const pending = useRef(false);
    useEffect(() => {
        let active = true;
        setSnapshot(undefined);
        setFeedback(INITIAL_FEEDBACK);
        const read = initialConfig === undefined ? client.unityProjectLaunchConfigGet(projectId) : Promise.resolve(initialConfig);
        void read.then((value) => {
            if (!active) return;
            setSnapshot(value); setArguments([...value.effectiveArguments]); setInherit(value.config.revision === 0);
        }).catch((caught: unknown) => { if (active) setFeedback({ busy: false, error: safeError(caught) }); });
        return () => { active = false; };
    }, [client, initialConfig, projectId]);
    const finish = () => {
        setFeedback(INITIAL_FEEDBACK); setOpen(false);
        onChanged?.();
    };
    const save = async () => {
        if (!canManage || snapshot === undefined || pending.current || conflict) return;
        pending.current = true; setFeedback({ busy: true }); setUnknown(false);
        try {
            // Reconcile an earlier lost response before repeating a write.
            const current = await client.unityProjectLaunchConfigGet(projectId);
            if (inherit ? current.config.revision === 0 : current.config.revision > 0 && JSON.stringify(current.config.arguments) === JSON.stringify(arguments_)) { finish(); return; }
            if (current.config.revision !== snapshot.config.revision) { setConflict(true); setFeedback(INITIAL_FEEDBACK); return; }
            if (inherit) await writeRequest("unityProjectLaunchConfigClear", projectId, current.config.revision);
            else await writeRequest("unityProjectLaunchConfigSet", projectId, arguments_, current.config.revision);
            finish();
        } catch (caught: unknown) {
            try {
                const current = await client.unityProjectLaunchConfigGet(projectId);
                if (inherit ? current.config.revision === 0 : current.config.revision > 0 && JSON.stringify(current.config.arguments) === JSON.stringify(arguments_)) { finish(); return; }
                if (current.config.revision !== snapshot.config.revision) { setConflict(true); setFeedback(INITIAL_FEEDBACK); return; }
            } catch { setUnknown(true); }
            setFeedback({ busy: false, error: safeError(caught) });
        }
        finally { pending.current = false; }
    };
    return <MaterialDialog dismissible={!feedback.busy} open={open} onClose={onClose} title={t("Unity launch arguments")}>
        {snapshot === undefined ? feedback.error === undefined ? <LoadingState title={t("Loading launch arguments…")} /> : null : <form onSubmit={(event) => { event.preventDefault(); void save(); }}>
            <Select label={t("Launch arguments")} value={inherit ? "default" : "custom"} disabled={!canManage || feedback.busy || conflict}
                onChange={(value) => { setInherit(value === "default"); setFeedback(INITIAL_FEEDBACK); }}
                options={[{ value: "default", label: t("Use global defaults") }, { value: "custom", label: t("Custom arguments") }]} />
            <UnityArgumentsEditor id="project-unity-argument" value={inherit ? snapshot.defaultArguments : arguments_}
                onChange={(next) => { setArguments(next); setFeedback(INITIAL_FEEDBACK); }} disabled={!canManage || feedback.busy || conflict} readOnly={inherit} />
            {conflict ? <div>{t("These arguments changed elsewhere. Close and reopen this editor to load the current values.")}</div> : null}
            <div className="dialog-actions">
                <DialogCloseButton disabled={feedback.busy} variant="text">{t("Cancel")}</DialogCloseButton>
                <Button disabled={!canManage || feedback.busy || conflict || (inherit && snapshot.config.revision === 0)} type="submit">{t(feedback.error === undefined ? "Save launch arguments" : "Retry")}</Button>
            </div>
        </form>}
        {snapshot === undefined ? <div className="dialog-actions"><DialogCloseButton variant="text">{t("Cancel")}</DialogCloseButton></div> : null}
        <MutationFeedback client={client} errorTitle={unknown ? t("Launch argument save result is unknown") : undefined} feedback={feedback} />
    </MaterialDialog>;
}

function Unity6MigrationDialog({ onClose, ...review }: Omit<Parameters<typeof Unity6MigrationReview>[0], "onBusyChange"> & { onClose(): void }) {
    const { t } = useTranslation();
    const [busy, setBusy] = useState(false);
    return <ModalDialog open dismissible={!busy} onClose={onClose} title={t("Review Unity migration")}>
        <Unity6MigrationReview {...review} onBusyChange={setBusy} />
    </ModalDialog>;
}

function Unity6MigrationReview({ client, initialPlan, project, onBusyChange, onFinished }: {
    client: GuiRpcClient; initialPlan: ProjectUnityMigrationPlan; project: ProjectSnapshot;
    onBusyChange(busy: boolean): void;
    onFinished(id: string): void;
}) {
    const { t } = useTranslation();
    const write = useGuiWrite(client, initialPlan.planId);
    const [inPlace, setInPlace] = useState(false);
    const source = project.rootPath;
    const split = Math.max(source.lastIndexOf("/"), source.lastIndexOf("\\"));
    const parent = source.slice(0, split + 1);
    const [leaf, setLeaf] = useState(source.slice(split + 1) + "-Unity6");
    const [copyPlan, setCopyPlan] = useState<Awaited<ReturnType<GuiRpcClient["projectPlanCopy"]>>["plan"]>();
    const [copy, setCopy] = useState<Awaited<ReturnType<GuiRpcClient["projectApplyCopy"]>>>();
    const [copyComplete, setCopyComplete] = useState(false);
    const [reviewedMigration, setReviewedMigration] = useState<ProjectUnityMigrationPlan>();
    const [migration, setMigration] = useState<string>();
    const [migrationState, setMigrationState] = useState<string>();
    const done = migrationState === "succeeded";
    const needsReview = migrationState === "failed" || migrationState === "cancelled";
    const [busy, setBusy] = useState(false);
    const pending = useRef(false);
    const [error, setError] = useState<RpcError>();
    const selected = reviewedMigration ?? initialPlan;
    const destination = inPlace ? displayPath(source) : displayChildPath(copyPlan?.targetParentCanonicalPath ?? parent, copyPlan?.normalizedTargetLeaf ?? leaf);
    const advance = async () => {
        if (pending.current || project.revision === undefined) return;
        pending.current = true;
        setBusy(true); onBusyChange(true); setError(undefined);
        try {
            if (!inPlace && copyPlan === undefined) {
                setCopyPlan((await write("projectPlanCopy", initialPlan.projectId, project.revision, { kind: "absolute", parentPath: parent, name: leaf })).plan);
            } else if (!inPlace && copyPlan !== undefined && copy === undefined) {
                const fresh = await write("projectPlanUnityMigration", initialPlan.projectId, initialPlan.targetInstallationId, project.revision);
                if (fresh.kind !== "planned" || fresh.plan.targetSdkVersion !== initialPlan.targetSdkVersion) throw { code: "project_unity_migration_plan_stale" };
                setCopy(await client.projectApplyCopy(copyPlan.planId, copyPlan.sourceProjectRevision, "inline"));
            } else if (needsReview || (copyComplete && reviewedMigration === undefined)) {
                const targetId = copy?.targetProjectId ?? initialPlan.projectId;
                const target = (await client.projectGet(targetId)).project;
                if (target.revision === undefined) throw { code: "project_not_registered" };
                const result = await write("projectPlanUnityMigration", targetId, initialPlan.targetInstallationId, target.revision);
                if (result.kind !== "planned" || result.plan.targetSdkVersion === undefined) throw { code: "project_unity_migration_plan_stale" };
                setReviewedMigration(result.plan);
                setMigration(undefined);
                setMigrationState(undefined);
            } else {
                const mode = inPlace ? { kind: "inPlace" } as const : reviewedMigration && copy && { kind: "copy", operationId: copy.operationId } as const;
                if (mode) {
                    setMigration((await client.projectApplyUnityMigration(selected.planId, selected.planId, "inline", mode)).operationId);
                }
            }
        } catch (caught: unknown) { setError(safeError(caught)); }
        finally { pending.current = false; setBusy(false); onBusyChange(false); }
    };
    const action = needsReview ? "Review migration" : inPlace || reviewedMigration ? "Apply reviewed plan" : copyComplete ? "Review migration" : copyPlan ? "Copy project" : "Review copy";
    return <>
        {copy === undefined && migration === undefined && <Select label={t("Migration target")} disabled={busy}
            value={inPlace ? "original" : "copy"} onChange={(value) => { setInPlace(value === "original"); setCopyPlan(undefined); setReviewedMigration(undefined); setError(undefined); }}
            options={[{ value: "copy", label: t("Migrate a copy") }, { value: "original", label: t("Upgrade in place") }]} />}
        {!inPlace && copyPlan === undefined && <TextField label={t("Copy folder name")} value={leaf} disabled={busy} onInput={setLeaf} />}
        <dl className="dialog-summary">
            <div><dt>{t("Source project")}</dt><dd title={displayPath(source)}>{displayPath(source)}</dd></div>
            <div><dt>{t("Destination")}</dt><dd title={destination}>{destination}</dd></div>
            <div><dt>Unity</dt><dd>{selected.sourceUnityVersion} → {selected.targetUnityVersion}</dd></div>
            <div><dt>{t("VRChat SDK")}</dt><dd>{selected.targetSdkVersion}</dd></div>
        </dl>
        {inPlace && <p>{t("Back up this project before upgrading in place.")}</p>}
        <p>{t("After uploading this avatar or world with Unity 6, you can no longer update it with Unity 2022.")}</p>
        {copy && <OperationFollow client={client} operationId={copy.operationId} title={t("Copy project")} onSnapshot={(op) => setCopyComplete(op.state === "succeeded")} />}
        {migration && <OperationFollow client={client} operationId={migration} title={t("Migrate Project Unity version")} onSnapshot={(op) => setMigrationState(op.state)} />}
        {done && <p>{t("Complete the VRChat SDK Upgrade Wizard in Unity.")}</p>}
        {error && <p role="alert">{t(requestErrorMessage(error.code))} <code>{error.code}</code></p>}
        <div className="dialog-actions"><DialogCloseButton disabled={busy} variant="tonal">{t("Close")}</DialogCloseButton>
            {done ? <DialogCloseButton afterClose={() => onFinished(selected.projectId)}>{t("Open project details")}</DialogCloseButton> :
                <Button type="button" disabled={busy || (migration !== undefined && !needsReview) || (!inPlace && (!leaf.trim() || (copy !== undefined && !copyComplete)))} onClick={() => void advance()}>{t(action)}</Button>}
        </div>
    </>;
}

export function ProjectUnityActions({ afterMigrationOpen = false, navigate, client, launchConfig, launchOptions, project, onChanged }: ActionProps & { navigate(path: string): void; afterMigrationOpen?: boolean; launchConfig: ProjectUnityLaunchConfigResult; launchOptions: UnityLaunchOptionsResult; project: ProjectSnapshot }) {
    const { t } = useTranslation();
    const writeRequest = useGuiWrite(client, project.projectId);
    const canLaunch = useCapability(capabilities.unityLaunch);
    const canManage = useCapability(capabilities.unityManage);
    const canMigrate = useCapability(capabilities.projectsUnityMigration);
    const [argumentsOpen, setArgumentsOpen] = useState(false);
    const [launchInstallationId, setLaunchInstallationId] = useState("");
    const [postMigrationLaunchOptions, setPostMigrationLaunchOptions] = useState<UnityLaunchOptionsResult>();
    const [targetVersion, setTargetVersion] = useState("");
    const [targetInstallationId, setTargetInstallationId] = useState("");
    const [migrationPlan, setMigrationPlan] = useState<ProjectUnityMigrationPlan>();
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const projectId = project.projectId;
    const projectRevision = project.revision;
    const handledMigrationOperation = useRef<string | undefined>(undefined);
    const migrationVersions = launchOptions.migrationVersionOptions ?? [];
    const targetInstallations = migrationVersions.find((option) => option.unityVersion === targetVersion)?.installations ?? [];
    const effectiveLaunchOptions = postMigrationLaunchOptions ?? launchOptions;
    const candidates = effectiveLaunchOptions.exactMatchingInstallations;
    const launchInstallation = candidates.length === 1 ? candidates[0] : candidates.find((item) => item.installationId === launchInstallationId);
    const launch = async () => {
        if (projectId === undefined || launchInstallation === undefined) return;
        setFeedback({ busy: true });
        try {
            await writeRequest("unityLaunch", projectId, launchInstallation.installationId, effectiveLaunchOptions.projectRevision);
            setFeedback(INITIAL_FEEDBACK);
        } catch (caught: unknown) {
            setFeedback({ busy: false, error: safeError(caught) });
        }
    };
    const chooseTargetVersion = (version: string) => {
        setTargetVersion(version);
        const option = migrationVersions.find((item) => item.unityVersion === version);
        setTargetInstallationId(option?.defaultInstallationId ?? "");
        setMigrationPlan(undefined);
    };
    const planMigration = async () => {
        if (projectId === undefined || projectRevision === undefined || targetInstallationId.length === 0) return;
        setFeedback({ busy: true });
        try {
            const result = await writeRequest("projectPlanUnityMigration", projectId, targetInstallationId, projectRevision);
            if (result.kind === "no_change") {
                setFeedback(INITIAL_FEEDBACK);
                return;
            }
            setMigrationPlan(result.plan);
            setFeedback({ busy: false });
        } catch (caught: unknown) {
            setFeedback({ busy: false, error: safeError(caught) });
        }
    };
    const applyMigration = async () => {
        if (migrationPlan === undefined || !migrationPlan.classification.supportedForApply) return;
        setFeedback({ busy: true });
        try {
            const result = await client.projectApplyUnityMigration(migrationPlan.planId, migrationPlan.planId);
            setMigrationPlan(undefined);
            setFeedback({ busy: false, operationId: result.operationId });
        } catch (caught: unknown) {
            setFeedback({ busy: false, error: safeError(caught) });
        }
    };
    const migrationFinished = useCallback(async (operation: Operation) => {
        if (!afterMigrationOpen || handledMigrationOperation.current === operation.operationId) return;
        handledMigrationOperation.current = operation.operationId;
        if (operation.state !== "succeeded") {
            setFeedback({ busy: false, error: { code: operation.errorCode ?? "internal_error", message: t("The Unity migration did not complete.") } });
            return;
        }
        if (projectId === undefined) return;
        setFeedback({ busy: true });
        try {
            const freshProject = (await client.projectGet(projectId)).project;
            if (freshProject.revision === undefined) throw { code: "project_not_registered" };
            const options = await client.unityLaunchOptions(projectId, freshProject.revision);
            setPostMigrationLaunchOptions(options);
            onChanged?.();
            if (options.exactMatchingInstallations.length === 0) {
                setFeedback(INITIAL_FEEDBACK);
                return;
            }
            if (options.exactMatchingInstallations.length > 1) {
                setLaunchInstallationId("");
                setFeedback(INITIAL_FEEDBACK);
                return;
            }
            await writeRequest("unityLaunch", projectId, options.exactMatchingInstallations[0]!.installationId, freshProject.revision);
            setFeedback(INITIAL_FEEDBACK);
        } catch (caught: unknown) {
            setFeedback({ busy: false, error: safeError(caught) });
        }
    }, [afterMigrationOpen, client, onChanged, projectId, t]);
    const unityWindow = useUnityWindowAction(client, project, () => void launch(),
        !canLaunch || projectRevision === undefined || launchInstallation === undefined,
        feedback.busy, capabilityUnavailableTitle(canLaunch, capabilities.unityLaunch, t));
    const { icon: unityIcon, label: unityLabel, ...unityButton } = unityWindow.action;
    return (
        <ActionSection title={t("Unity actions")}>
            <p><Translated message="Project Unity version: {version}" values={{ version: <strong>{project.unityVersion}</strong> }} /></p>
            {effectiveLaunchOptions.exactMatchingInstallations.length > 1 ? <Select id="launch-installation" label={t("Unity installation for this launch")} onChange={setLaunchInstallationId} options={[{ label: t("Choose an installation"), value: "" }, ...effectiveLaunchOptions.exactMatchingInstallations.map((item) => ({ label: `Unity ${item.unityVersion} · ${item.architecture}`, value: item.installationId }))]} value={launchInstallationId} /> : null}
            <Button {...unityButton} type="button">{unityIcon}{unityLabel}</Button>
            <Button disabled={!canManage || feedback.busy || projectId === undefined} onClick={() => setArgumentsOpen(true)} title={capabilityUnavailableTitle(canManage, capabilities.unityManage, t)} type="button" variant="tonal">{t("Edit launch arguments")}</Button>
            {!argumentsOpen || projectId === undefined ? null : <ProjectLaunchArgumentsDialog client={client} launchConfig={launchConfig} onChanged={onChanged} onClose={() => setArgumentsOpen(false)} projectId={projectId} />}
            <h3>{t("Migrate Project Unity version")}</h3>
            <Select id="project-unity-version" label={t("Target Unity version")} onChange={chooseTargetVersion} options={[{ label: t("Current · {version}", { version: launchOptions.projectUnityVersion }), value: "" }, ...migrationVersions.map(({ unityVersion }) => ({ label: unityVersion, value: unityVersion }))]} value={targetVersion} />
            {targetInstallations.length > 1 ? <Select id="migration-installation" label={t("Target Unity installation")} onChange={setTargetInstallationId} options={[{ label: t("Choose an installation"), value: "" }, ...targetInstallations.map((item) => ({ label: `${targetVersion} · ${item.architecture}`, value: item.installationId }))]} value={targetInstallationId} /> : null}
            <Button disabled={!canMigrate || feedback.busy || targetInstallationId.length === 0 || projectRevision === undefined} onClick={() => void planMigration()} title={capabilityUnavailableTitle(canMigrate, capabilities.projectsUnityMigration, t)} type="button" variant="tonal">{t("Review migration")}</Button>
            {migrationPlan?.targetSdkVersion === undefined ? null : <Unity6MigrationDialog key={migrationPlan.planId}
                client={client} initialPlan={migrationPlan} project={project} onClose={() => setMigrationPlan(undefined)}
                onFinished={(id) => { setMigrationPlan(undefined); onChanged?.(); navigate("/projects/" + encodeURIComponent(id) + "/packages"); }} />}
            <PlanDialog applyDisabled={migrationPlan?.classification.supportedForApply === false} busy={feedback.busy} onApply={applyMigration} onClose={() => setMigrationPlan(undefined)} open={migrationPlan !== undefined && migrationPlan.targetSdkVersion === undefined} title={t("Review Unity migration")}>
                {migrationPlan === undefined ? null : <dl className="dialog-summary"><div><dt>{t("From")}</dt><dd>{migrationPlan.sourceUnityVersion}</dd></div><div><dt>{t("To")}</dt><dd>{migrationPlan.targetUnityVersion}</dd></div><div><dt>{t("Classification")}</dt><dd>{t(humanize(migrationPlan.classification.kind))}</dd></div><div><dt>{t("Supported")}</dt><dd>{migrationPlan.classification.supportedForApply ? t("Yes") : t("No")}</dd></div></dl>}
                {feedback.error === undefined ? null : <div role="alert" data-notification-error={feedback.error.code}><p>{t(requestErrorMessage((feedback.error).code))}</p><code>{(feedback.error).code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}</div>}
            </PlanDialog>
            {feedback.operationId === undefined ? null : <OperationFollow client={client} operationId={feedback.operationId} onTerminal={migrationFinished} background />}
        </ActionSection>
    );
}

export function ProjectUnityWorkspaceActions({ client, launchOptions, navigate, onChanged, project, renderLaunch }: {
    client: GuiRpcClient;
    launchOptions: UnityLaunchOptionsResult;
    navigate(path: string): void;
    onChanged(): void;
    project: ProjectSnapshot;
    renderLaunch(action: ProjectUnityLaunchAction): ReactNode;
}) {
    const { t } = useTranslation();
    const canMigrate = useCapability(capabilities.projectsUnityMigration);
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const unityLaunch = useProjectUnityLaunch({ client, navigate, onLaunchSettled: onChanged, project });
    const [migrationVersion, setMigrationVersion] = useState<string>();
    const writeRequest = useGuiWrite(client, project.projectId, migrationVersion);
    const [migrationInstallationId, setMigrationInstallationId] = useState("");
    const [migrationChooserOpen, setMigrationChooserOpen] = useState(false);
    const [unity6Busy, setUnity6Busy] = useState(false);
    const [migrationPlan, setMigrationPlan] = useState<ProjectUnityMigrationPlan>();
    const [submitted, setSubmitted] = useState(false);
    const pending = useRef(false);
    const isCurrent = useActionScope(client);
    const projectId = project.projectId;
    const projectRevision = project.revision;
    const migrationVersions = launchOptions.migrationVersionOptions ?? [];
    const migrationInstallations = migrationVersions.find((option) => option.unityVersion === migrationVersion)?.installations ?? [];

    const planMigration = async (installationId: string) => {
        if (!canMigrate || pending.current || projectId === undefined || projectRevision === undefined) return;
        pending.current = true;
        setFeedback({ busy: true });
        try {
            const result = await writeRequest("projectPlanUnityMigration", projectId, installationId, projectRevision);
            if (!isCurrent()) return;
            setSubmitted(false);
            setMigrationChooserOpen(false);
            if (result.kind === "no_change") {
                setMigrationVersion(undefined);
                setFeedback(INITIAL_FEEDBACK);
                return;
            }
            setMigrationPlan(result.plan);
            setFeedback({ busy: false });
        } catch (caught: unknown) {
            if (!isCurrent()) return;
            if (!migrationChooserOpen) setMigrationVersion(undefined);
            setFeedback({ busy: false, error: safeError(caught) });
        } finally { pending.current = false; }
    };
    const chooseMigrationVersion = (version: string) => {
        const option = migrationVersions.find((item) => item.unityVersion === version);
        setMigrationVersion(option?.unityVersion);
        setFeedback(INITIAL_FEEDBACK);
        setMigrationPlan(undefined);
        if (option === undefined) return;
        if (option.defaultInstallationId !== undefined) {
            void planMigration(option.defaultInstallationId);
            return;
        }
        setMigrationInstallationId("");
        setMigrationChooserOpen(true);
    };
    const applyMigration = async () => {
        const recovering = operationRequestOutcomeUnknown(feedback.error);
        if (!canMigrate || pending.current || (submitted && !recovering) || migrationPlan === undefined || !migrationPlan.classification.supportedForApply) return;
        pending.current = true; setSubmitted(true);
        setFeedback({ busy: true });
        try {
            const result = await client.projectApplyUnityMigration(migrationPlan.planId, migrationPlan.planId);
            if (!isCurrent()) return;
            setMigrationPlan(undefined);
            setFeedback({ busy: false, operationId: result.operationId });
        } catch (caught: unknown) {
            if (isCurrent()) setFeedback({ busy: false, error: writeRecoveryError(safeError(caught), recovering) });
        } finally { pending.current = false; }
    };

    return (
        <>
            <Select
                className="project-unity-version"
                disabled={!canMigrate || feedback.busy || projectRevision === undefined}
                label={t("Unity version")}
                onChange={chooseMigrationVersion}
                options={[
                    { label: `Unity ${launchOptions.projectUnityVersion}`, value: launchOptions.projectUnityVersion },
                    ...migrationVersions.map(({ unityVersion }) => ({ label: `Unity ${unityVersion}`, value: unityVersion }))
                ]}
                value={migrationVersion ?? launchOptions.projectUnityVersion}
            />
            {renderLaunch({ ...unityLaunch.action, disabled: unityLaunch.action.disabled || feedback.busy })}
            {unityLaunch.dialogs}
            <ModalDialog dismissible={!feedback.busy && !unity6Busy}
                onClose={() => { setMigrationPlan(undefined); setMigrationChooserOpen(false); setMigrationVersion(undefined); setFeedback(INITIAL_FEEDBACK); }}
                open={migrationChooserOpen || migrationPlan !== undefined}
                title={migrationChooserOpen ? t("Choose Unity {version} installation", { version: migrationVersion ?? "" }) : t("Review Unity migration")}>
                {migrationChooserOpen ? <>
                    <Select label={t("Target Unity installation")} onChange={setMigrationInstallationId} disabled={feedback.busy} options={[{ label: t("Choose an installation"), value: "" }, ...migrationInstallations.map((item) => ({ label: `${migrationVersion} · ${item.architecture}`, value: item.installationId }))]} value={migrationInstallationId} />
                    {feedback.error === undefined ? null : <div role="alert" data-notification-error={feedback.error.code}><p>{t(requestErrorMessage(feedback.error.code))}</p><code>{feedback.error.code}</code></div>}
                    <div className="dialog-actions">
                        <DialogCloseButton disabled={feedback.busy} variant="tonal">{t("Cancel")}</DialogCloseButton>
                        <Button disabled={migrationInstallationId.length === 0 || feedback.busy} onClick={() => void planMigration(migrationInstallationId)} type="button">{t("Review migration")}</Button>
                    </div>
                </> : migrationPlan === undefined ? null : migrationPlan.targetSdkVersion !== undefined ? <Unity6MigrationReview key={migrationPlan.planId}
                    client={client} initialPlan={migrationPlan} onBusyChange={setUnity6Busy} project={project}
                    onFinished={(id) => { setMigrationPlan(undefined); onChanged(); navigate("/projects/" + encodeURIComponent(id) + "/packages"); }} />
                    : <PlanReview applyDisabled={(submitted && !operationRequestOutcomeUnknown(feedback.error)) || !migrationPlan.classification.supportedForApply} busy={feedback.busy} onApply={applyMigration}
                        onBack={migrationInstallations.length > 1 ? () => { setMigrationPlan(undefined); setMigrationChooserOpen(true); } : undefined}>
                        <dl className="dialog-summary"><div><dt>{t("From")}</dt><dd>{migrationPlan.sourceUnityVersion}</dd></div><div><dt>{t("To")}</dt><dd>{migrationPlan.targetUnityVersion}</dd></div><div><dt>{t("Classification")}</dt><dd>{t(humanize(migrationPlan.classification.kind))}</dd></div><div><dt>{t("Supported")}</dt><dd>{migrationPlan.classification.supportedForApply ? t("Yes") : t("No")}</dd></div></dl>
                        {feedback.error === undefined ? null : <div role="alert" data-notification-error={feedback.error.code}><p>{t(requestErrorMessage(feedback.error.code))}</p><code>{feedback.error.code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}{submitted && operationRequestOutcomeUnknown(feedback.error) ? t("The result of this request is unknown.") : undefined}</div>}
                    </PlanReview>}
            </ModalDialog>

        </>
    );
}

export function useActionScope(client: GuiRpcClient, active = true) {
    const holder = useRef({ client, active: true });
    if (holder.current.client !== client) {
        holder.current.active = false;
        holder.current = { client, active: true };
    }
    const scope = holder.current;
    const visible = useRef(active);
    visible.current = active;
    useEffect(() => { scope.active = true; return () => { scope.active = false; }; }, [scope]);
    return () => scope.active && holder.current === scope && visible.current;
}

export function BackupCreateDialog({ client, onClose, project }: { client: GuiRpcClient; onClose(): void; project: ProjectSnapshot }) {
    const { t } = useTranslation();
    const available = useCapability(capabilities.backupsCreate);
    const projectId = project.projectId;
    const [defaults, setDefaults] = useState<BackupCreateDefaultsResult>();
    const [overrides, setOverrides] = useState<Partial<BackupCreateDefaultsResult["options"]>>({});
    const options = defaults === undefined ? undefined : { ...defaults.options, ...overrides };
    const [fileNameOverride, setFileNameOverride] = useState<string>();
    const fileName = fileNameOverride ?? defaults?.fileName ?? "";
    const [directoryOverride, setDirectoryOverride] = useState<string>();
    const directory = directoryOverride ?? defaults?.backupDirectory ?? "";
    const [completed, setCompleted] = useState(false);
    const name = fileName.trim();
    const onlyFileName = !name.includes("/") && !name.includes("\\");
    const zipName = name.toLowerCase().endsWith(".zip") ? name : name + ".zip";
    const attempt = useRef<BackupCreateParams | undefined>(undefined);
    const [readGeneration, setReadGeneration] = useState(0);
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const [choosing, setChoosing] = useState(false);
    const showLoading = useDelayedPending(options === undefined && feedback.error === undefined);
    const unknown = attempt.current !== undefined && operationRequestOutcomeUnknown(feedback.error);
    const editingDisabled = feedback.busy || choosing || unknown;
    const pending = useRef(false);
    const isCurrent = useActionScope(client);
    useEffect(() => {
        let active = true;
        setDefaults(undefined);
        setOverrides({});
        setFileNameOverride(undefined);
        setDirectoryOverride(undefined);
        if (projectId === undefined) {
            setFeedback({ busy: false, error: safeError({ code: "project_not_registered" }) });
            return;
        }
        setFeedback(INITIAL_FEEDBACK);
        void client.backupCreateDefaults({ projectId }).then((snapshot) => {
            if (active) setDefaults(snapshot);
        }).catch((caught: unknown) => { if (active) setFeedback({ busy: false, error: safeError(caught) }); });
        return () => { active = false; };
    }, [client, projectId, readGeneration]);
    const chooseDirectory = async () => {
        if (pending.current || unknown) return;
        pending.current = true;
        attempt.current = undefined;
        setChoosing(true);
        setFeedback(INITIAL_FEEDBACK);
        try {
            const selected = await client.selectDirectory(directory || defaults?.backupDirectory);
            if (isCurrent() && selected !== undefined) setDirectoryOverride(selected);
        } catch (caught: unknown) {
            if (isCurrent()) setFeedback({ busy: false, error: safeError(caught) });
        } finally {
            pending.current = false;
            if (isCurrent()) setChoosing(false);
        }
    };
    const ready = directory.trim() !== "" && name !== "" && onlyFileName;
    const canSubmit = available && !choosing && !feedback.busy && defaults !== undefined && project.revision !== undefined && (unknown || ready);
    const create = async () => {
        if (!canSubmit || pending.current || options === undefined || projectId === undefined || project.revision === undefined) return;
        const params = unknown ? attempt.current : {
            projectId,
            expectedRevision: project.revision,
            compressionMode: options.compressionMode,
            excludeVpmPackages: !options.includeVpmPackages,
            includeLibrary: options.includeLibrary,
            destinationFile: childPath(directory, zipName),
            idempotencyKey: crypto.randomUUID(),
        };
        if (params === undefined) return;
        attempt.current = params;
        pending.current = true;
        setFeedback({ busy: true });
        try {
            await client.backupCreate(params);
            if (!isCurrent()) return;
            attempt.current = undefined;
            setFeedback(INITIAL_FEEDBACK);
            setCompleted(true);
        } catch (caught: unknown) {
            if (isCurrent()) {
                const failure = writeRecoveryError(safeError(caught), unknown);
                if (!operationRequestOutcomeUnknown(failure)) attempt.current = undefined;
                setFeedback({ busy: false, error: failure });
            }
        } finally { pending.current = false; }
    };
    return <MaterialDialog dismissible={!feedback.busy && !choosing} onClose={onClose} open={!completed} title={t("Create backup")}>
        <div className="project-create-flow">
            {options === undefined ? showLoading ? <LoadingState title={t("Loading backup defaults…")} /> : null : <>
                <TextField disabled={editingDisabled} error={!onlyFileName} label={t("File name")} onInput={setFileNameOverride} required
                    supportingText={onlyFileName ? undefined : t("Enter a file name without a folder path.")} value={fileName} />
                <div className="project-target-picker">
                    <PathField disabled={editingDisabled} label={t("Save location")} onInput={setDirectoryOverride} value={directory} />
                    <Button disabled={editingDisabled} onClick={() => void chooseDirectory()} type="button" variant="tonal">{t("Choose directory")}</Button>
                </div>
                <Select disabled={editingDisabled} id="backup-compression" label={t("Compression")}
                    onChange={(compressionMode) => setOverrides({ ...overrides, compressionMode: compressionMode as typeof options.compressionMode })}
                    options={backupCompressionOptions(t)} value={options.compressionMode} />
                <Checkbox disabled={editingDisabled} checked={options.includeVpmPackages} label={t("Keep packages in backups")} onChange={(includeVpmPackages) => setOverrides({ ...overrides, includeVpmPackages })} />
                <Checkbox disabled={editingDisabled} checked={options.includeLibrary} label={t("Keep Library cache in backups")} onChange={(includeLibrary) => setOverrides({ ...overrides, includeLibrary })} />
            </>}
            {feedback.error === undefined ? null : options === undefined ? <div role="alert"><strong>{t("Backup defaults could not be loaded.")}</strong><p>{t(requestErrorMessage(feedback.error.code))}</p><code>{feedback.error.code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}
                <Button onClick={() => setReadGeneration((value) => value + 1)} type="button" variant="text">{t("Retry")}</Button>
            </div> : <div role="alert" data-notification-error={feedback.error.code}><p>{t(requestErrorMessage(feedback.error.code))}</p><code>{feedback.error.code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}{unknown ? t("The result of this request is unknown.") : undefined}</div>}
            <div className="dialog-actions">
                <DialogCloseButton disabled={feedback.busy || choosing} variant="text">{t(unknown ? "Close" : "Cancel")}</DialogCloseButton>
                <Button disabled={!canSubmit} onClick={() => void create()} type="button">{t(unknown ? "Retry" : "Create backup")}</Button>
            </div>
        </div>
    </MaterialDialog>;
}

export function OperationActions({ client, operation, onChanged }: ActionProps & { operation: Operation }) {
    const { t } = useTranslation();
    const available = useCapability(capabilities.operations);
    const [confirm, setConfirm] = useState(false);
    const writeRequest = useGuiWrite(client, confirm, operation.operationId);
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const pending = useRef(false);
    const isCurrent = useActionScope(client);
    const terminal = isTerminal(operation.state);
    const cancel = async () => {
        if (!available || terminal || operation.state === "cancelling" || pending.current) return;
        pending.current = true; setFeedback({ busy: true });
        try {
            await writeRequest("operationCancel", operation.operationId, operation.revision);
            if (!isCurrent()) return;
            setConfirm(false); setFeedback({ busy: false }); onChanged?.();
        } catch (caught: unknown) {
            if (isCurrent()) setFeedback({ busy: false, error: safeError(caught) });
        } finally { pending.current = false; }
    };
    return <ActionSection title={t("Operation control")}>
        <Button className="material-button--danger" disabled={!available || terminal || operation.state === "cancelling" || feedback.busy} onClick={() => { setFeedback(INITIAL_FEEDBACK); setConfirm(true); }} title={capabilityUnavailableTitle(available, capabilities.operations, t)} type="button" variant="text">{t("Cancel operation")}</Button>
        <MaterialDialog dismissible={!feedback.busy} onClose={() => { setConfirm(false); setFeedback(INITIAL_FEEDBACK); }} open={confirm} title={t("Request cancellation?")}>
            <p>{t("Cancellation is cooperative. The operation remains authoritative until the daemon reports a terminal state.")}</p>
            {feedback.error === undefined ? null : <div role="alert" data-notification-error={feedback.error.code}><p>{t(requestErrorMessage((feedback.error).code))}</p><code>{(feedback.error).code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}</div>}
            <div className="dialog-actions"><DialogCloseButton disabled={feedback.busy} variant="text">{t("Back")}</DialogCloseButton><Button className="material-button--danger" disabled={!available || feedback.busy || terminal || operation.state === "cancelling"} onClick={() => void cancel()} type="button">{t("Confirm")}</Button></div>
        </MaterialDialog>
    </ActionSection>;
}

export function ExtensionInstallPanel({ client, onChanged, onAccepted, sourceKind = "online", initialUrl = "", initialPath = "", update }: ActionProps & {
    update?: ExtensionRecord;
    sourceKind?: "online" | "local";
    initialUrl?: string;
    initialPath?: string;
    onAccepted?(operationId: string): void;
}) {
    const { t, locale } = useTranslation();
    const completeDialog = useUtilityDialogComplete();
    const available = useCapability(capabilities.extensionsLifecycle);
    const remoteAvailable = useCapability(capabilities.extensionsRemoteInstall);
    const [path, setPath] = useState(initialPath);
    const mode = sourceKind;
    const [url, setUrl] = useState(initialUrl);
    const [source, setSource] = useState<import("@alcomd/sdk").ExtensionSourcePreview>();
    const [version, setVersion] = useState("");
    const visibleVersions = source?.versions ?? [];
    const selectedSourceVersion = visibleVersions.find((item) => item.version === version);
    const displayName = selectedSourceVersion && localizedDisplayText(selectedSourceVersion, "displayName", locale);
    const description = selectedSourceVersion && localizedDisplayText(selectedSourceVersion, "description", locale);
    const [enable, setEnable] = useState(false);
    const [dataChoice, setDataChoice] = useState<"reuse" | "fresh">();
    const [plan, setPlan] = useState<ExtensionPlan>();
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const [submitted, setSubmitted] = useState(false);
    useUtilityDialogBusy(feedback.busy && submitted);
    const scopeCurrent = useActionScope(client);
    const dialogActive = useDialogActive();
    const current = () => scopeCurrent() && dialogActive();
    const pending = useRef(false);
    const submit = useRef<(() => Promise<import("@alcomd/sdk").ExtensionOperationResult>) | undefined>(undefined);
    const run = async (preview = false) => {
        const recovering = submitted && operationRequestOutcomeUnknown(feedback.error);
        if (!available || pending.current || (submitted && !recovering) || (plan === undefined && (mode === "local" ? path.trim().length === 0 : !remoteAvailable || source === undefined || version.length === 0))) return;
        pending.current = true;
        setFeedback({ busy: true });

        try {
            if (preview) {
                const { plan: reviewed } = update !== undefined
                    ? await client.extensionPlanUpdate({
                        extensionId: update.extensionId, expectedRevision: update.revision, dataChoice,
                        ...(mode === "local" ? { packagePath: path } : { url: source!.url, version, expectedSourceFingerprint: source!.sourceFingerprint })
                    })
                    : mode === "local"
                        ? await client.extensionPlanInstall(path, 0, { enable, dataChoice })
                        : await client.extensionPlanInstallFromSource(source!.url, version, source!.sourceFingerprint, { enable, dataChoice });
                if (!current()) return;
                if (!reviewed.planFingerprint || reviewed.action !== (update ? "update" : "install")
                    || (update && reviewed.extensionId !== update.extensionId)) throw { code: "internal_error" };
                setPlan(reviewed);
                setFeedback(INITIAL_FEEDBACK);
                return;
            }
            if (!recovering) {
                if (plan) {
                    const { planId } = plan;
                    submit.current = update
                        ? () => client.extensionApplyUpdate({ planId, idempotencyKey: planId })
                        : () => client.extensionApplyInstall(planId, planId);
                } else {
                    const input = {
                        ...(mode === "local" ? { packagePath: path } : { url: source!.url, version, expectedSourceFingerprint: source!.sourceFingerprint }),
                        dataChoice, idempotencyKey: crypto.randomUUID()
                    };
                    submit.current = update
                        ? () => client.extensionUpdate({ ...input, extensionId: update.extensionId, expectedRevision: update.revision })
                        : () => client.extensionInstall({ ...input, enable });
                }
            }
            if (!submit.current) throw { code: "internal_error" };
            setSubmitted(true);
            const result = await submit.current();
            if (!current()) return;
            setFeedback({ busy: false, operationId: result.operationId });
            onAccepted?.(result.operationId);
            completeDialog?.();
        } catch (caught: unknown) {
            if (!current()) return;
            const error = writeRecoveryError(safeError(caught), recovering);
            if (mode === "online" && plan === undefined && error.code === "revision_conflict") { setSource(undefined); setVersion(""); }
            if (!operationRequestOutcomeUnknown(error)) { submit.current = undefined; setSubmitted(false); setPlan(undefined); }
            setFeedback({ busy: false, error });
        } finally { pending.current = false; }
    };
    const chooseFile = async () => {
        if (pending.current) return;
        pending.current = true; setFeedback({ busy: true });
        try {
            const selected = await client.selectFile("extensionPackage", path);
            if (current()) {
                if (selected !== undefined) { setPath(selected); }
                setFeedback(INITIAL_FEEDBACK);
            }
        } catch (caught) { if (current()) setFeedback({ busy: false, error: safeError(caught) }); }
        finally { pending.current = false; }
    };
    const inspectSource = async () => {
        if (!remoteAvailable || pending.current || !url.trim()) return;
        pending.current = true;
        setSource(undefined); setVersion(""); setFeedback({ busy: true });
        try {
            const preview = update && url === initialUrl
                ? await client.extensionCheckUpdate({ extensionId: update.extensionId })
                : await client.extensionInspectSource(url);
            if (!current()) return;
            setSource(preview);
            // Core returns SemVer-descending versions; prereleases require an explicit selection.
            setVersion(stableInstallVersions(preview)[0]?.version ?? "");
            setFeedback(INITIAL_FEEDBACK);
        } catch (caught) { if (current()) setFeedback({ busy: false, error: safeError(caught) }); }
        finally { pending.current = false; }
    };
    return <section aria-label={plan === undefined ? t("Extension install input") : t("Preview extension")} aria-busy={feedback.busy}>
        {feedback.operationId !== undefined ? <div className="dialog-actions"><DialogCloseButton variant="text">{t("Close")}</DialogCloseButton></div> : plan === undefined ? <form onSubmit={(event) => { event.preventDefault(); void (mode === "online" && source === undefined ? inspectSource() : run()); }}>
            {mode === "local" ? <div className="project-target-picker">
                <PathField disabled={feedback.busy || submitted} id="extension-package" label={t("Extension package")} maxLength={32768} onInput={(value) => { setPath(value); setFeedback(INITIAL_FEEDBACK); }} required value={path} />
                <Button disabled={feedback.busy || submitted} onClick={() => void chooseFile()} type="button" variant="tonal">{t("Select")}</Button>
            </div> : <>
                <TextField disabled={feedback.busy || submitted} id="extension-source-url" label={t("Extension source URL")} onKeyDown={(event) => { if (event.key === "Enter" && !event.nativeEvent.isComposing) { event.preventDefault(); void (source === undefined ? inspectSource() : run()); } }} maxLength={8192} value={url} onInput={(value) => { setUrl(value); setSource(undefined); setVersion(""); setFeedback(INITIAL_FEEDBACK); }} required type="url" />
                {source === undefined ? null : <section className="extension-source-preview" aria-label={t("Extension source preview")}>
                    {displayName === undefined ? null : <h3 lang="">{displayName}</h3>}
                    <p>{source.extensionId}</p>
                    {description === undefined ? null : <p lang="">{description}</p>}
                    <Select disabled={feedback.busy || submitted} id="extension-source-version" label={t("Version")} options={[{ value: "", label: t("Choose a version") }, ...visibleVersions.map((item) => ({ value: item.version, label: item.version + (item.apiMajor === 1 ? "" : " · " + t("Unsupported API")), disabled: item.apiMajor !== 1 }))]} value={version} onChange={setVersion} />
                </section>}
            </>}
            {mode !== "online" || source !== undefined ? <>
                {update === undefined ? <Checkbox checked={enable} onChange={setEnable} disabled={feedback.busy || submitted} label={t("Enable after installation")} /> : null}
                <Select id="extension-data" label={t("Previous data")} value={dataChoice ?? ""} disabled={feedback.busy || submitted}
                    options={[{ value: "", label: t("Ask if the source changed") }, { value: "reuse", label: t("Reuse existing data") }, { value: "fresh", label: t("Start fresh and keep a copy") }]}
                    onChange={(value) => setDataChoice(value === "reuse" || value === "fresh" ? value : undefined)} />
            </> : null}
            <div className="dialog-actions"><UtilityDialogCancel />
                {(mode === "local" ? !!path.trim() : !!version && source !== undefined) ? <Button disabled={feedback.busy || submitted || !available} onClick={() => void run(true)} type="button" variant="text">{t(update ? "Review update" : "Preview extension")}</Button> : null}
                <LoadingButton disabled={feedback.busy || !available || submitted || (mode === "local" ? !path.trim() : !remoteAvailable || (source === undefined ? !url.trim() : !version))} loading={feedback.busy} title={capabilityUnavailableTitle(available, capabilities.extensionsLifecycle, t)} type="submit">{t(mode === "online" && source === undefined ? "Continue" : update ? "Update extension" : "Install extension")}</LoadingButton></div>
        </form> : <>
            <ExtensionReview plan={plan} />
            <div className="dialog-actions">
                <UtilityDialogCancel disabled={feedback.busy} label={t("Close")} />
                {submitted ? null : <LoadingButton disabled={!available} loading={feedback.busy} onClick={() => void run()} type="button">{t(update ? "Update extension" : "Install extension")}</LoadingButton>}
            </div>
        </>}
        {submitted && operationRequestOutcomeUnknown(feedback.error) ? <div role="alert" data-notification-error={feedback.error!.code}><p>{t(requestErrorMessage(feedback.error!.code))}</p><p>{t("The result of this request is unknown.")}</p><Button disabled={feedback.busy} onClick={() => void run()} type="button">{t("Retry")}</Button></div> : feedback.operationId !== undefined ? null : <MutationFeedback client={client} feedback={feedback} onOperationTerminal={onAccepted === undefined ? () => onChanged?.() : undefined} />}
    </section>;
}

export function stableInstallVersions(source: import("@alcomd/sdk").ExtensionSourcePreview) {
    return source.versions.filter((item) => item.apiMajor === 1 && !item.version.split("+")[0]!.includes("-"));
}

export function ExtensionActions({ client, extension, sourceUrl, onChanged, onAccepted, operationActive = false }: ActionProps & { extension: ExtensionRecord; sourceUrl?: string; onAccepted?(operationId: string): void; operationActive?: boolean }) {
    const { t, locale } = useTranslation();
    const displayName = localizedDisplayText(extension, "displayName", locale) ?? extension.displayName;
    const canManageLifecycle = useCapability(capabilities.extensionsLifecycle);
    const [mode, setMode] = useState<"none" | "online" | "local" | "uninstall">("none");
    const writeRequest = useGuiWrite(client, mode, extension.extensionId);
    const [plan, setPlan] = useState<ExtensionPlan>();
    const [deleteData, setDeleteData] = useState(false);
    const [feedback, setFeedback] = useState(INITIAL_FEEDBACK);
    const [submitted, setSubmitted] = useState(false);
    const current = useActionScope(client);
    const pending = useRef(false);
    const close = () => { if (!pending.current) { setMode("none"); setPlan(undefined); setFeedback(INITIAL_FEEDBACK); } };
    const open = (next: "online" | "local" | "uninstall") => { if (!pending.current && !operationActive) { setMode(next); setPlan(undefined); setSubmitted(false); setDeleteData(false); setFeedback(INITIAL_FEEDBACK); } };
    const run = async (kind: "enable" | "disable" | "plan" | "apply") => {
        if (pending.current || operationActive || !canManageLifecycle) return;
        const recovering = kind === "apply" && submitted && operationRequestOutcomeUnknown(feedback.error);
        if (kind === "apply" && (plan === undefined || (submitted && !recovering))) return;
        pending.current = true;
        setFeedback({ busy: true });
        try {
            if (kind === "plan") {
                const result = await client.extensionPlanUninstall(extension.extensionId, extension.revision, deleteData ? "delete_data" : "retain_data");
                if (!current()) return;
                setPlan(result.plan);
                setFeedback({ busy: false });
            } else if (kind === "apply" && plan !== undefined) {
                setSubmitted(true);
                const result = await client.extensionApplyUninstall(plan.planId, plan.planId);
                if (!current()) return;
                setPlan(undefined);
                setMode("none");
                setFeedback({ busy: false, operationId: result.operationId });
                onAccepted?.(result.operationId);
            } else if (kind === "enable" || kind === "disable") {
                await (kind === "enable" ? writeRequest("extensionEnable", extension.extensionId, extension.revision, quarantined ? { recover: true } : {}) : writeRequest("extensionDisable", extension.extensionId, extension.revision));
                if (!current()) return;
                setFeedback({ busy: false });
                onChanged?.();
            }
        } catch (caught: unknown) {
            if (current()) {
                const error = writeRecoveryError(safeError(caught), recovering);
                if (!operationRequestOutcomeUnknown(error)) setSubmitted(false);
                setFeedback({ busy: false, error });
            }
        } finally { pending.current = false; }
    };
    const blocked = extension.desiredState === "uninstalling" || operationActive;
    const quarantined = extension.quarantineState === "quarantined";
    return <ActionSection title={t("Extension management")}>
        <div className="action-row">
            {extension.desiredState === "installed_disabled" || quarantined ? (
                <Button disabled={!canManageLifecycle || feedback.busy || blocked || (extension.desiredState === "enabled" && !quarantined)}
                    onClick={() => void run("enable")} type="button" variant="tonal">{quarantined ? t("Recover extension") : t("Enable")}</Button>
            ) : null}
                {extension.desiredState === "enabled" ? <Button disabled={!canManageLifecycle || feedback.busy || blocked}
                    onClick={() => void run("disable")} type="button" variant="tonal">{t("Disable")}</Button> : null}
            <Button disabled={feedback.busy || blocked || !canManageLifecycle} onClick={() => open("online")} type="button" variant="text">{t(sourceUrl ? "Check for updates" : "Update from URL")}</Button>
            <Button disabled={feedback.busy || blocked || !canManageLifecycle} onClick={() => open("local")} type="button" variant="text">{t("Update from file")}</Button>
                <Button className="material-button--danger" disabled={!canManageLifecycle || feedback.busy || blocked} onClick={() => open("uninstall")} type="button" variant="text">{t("Uninstall extension")}</Button>
        </div>
        {mode === "local" || mode === "online" ? <UtilityActionDialog wide title={t("Update extension")} onClose={close}>
            <ExtensionInstallPanel client={client} sourceKind={mode} initialUrl={sourceUrl} update={extension} onAccepted={onAccepted} />
        </UtilityActionDialog> : null}
        <MaterialDialog dismissible={!feedback.busy} open={mode === "uninstall"} onClose={close} title={plan === undefined ? t("Uninstall extension") : t("Review extension uninstall")}>
            <p className="extension-package-id">
                {displayName === extension.extensionId ? null : <><strong lang="">{displayName}</strong>{" "}</>}
                <code>{extension.extensionId}</code>
            </p>
            {feedback.operationId !== undefined ? <div className="dialog-actions"><DialogCloseButton variant="text">{t("Close")}</DialogCloseButton></div> : plan === undefined ? <>
                <p>{t("Review the removal before applying it.")}</p>
                <Checkbox disabled={feedback.busy} checked={deleteData} label={t("Delete extension-owned data during uninstall")} onChange={setDeleteData} />
                <div className="dialog-actions"><DialogCloseButton disabled={feedback.busy} variant="text">{t("Cancel")}</DialogCloseButton><Button disabled={!canManageLifecycle || feedback.busy} onClick={() => void run("plan")} type="button">{t("Create uninstall plan")}</Button></div>
            </> : <>
                <dl className="dialog-summary"><div><dt>{t("Extension")}</dt><dd>{plan.extensionId}</dd></div><div><dt>{t("Version")}</dt><dd>{plan.version}</dd></div><div><dt>{t("Data")}</dt><dd>{t(humanize(plan.dataDisposition))}</dd></div></dl>
                <div className="dialog-actions"><DialogCloseButton disabled={feedback.busy || submitted} variant="text">{t("Discard plan")}</DialogCloseButton><Button disabled={!canManageLifecycle || feedback.busy || (submitted && !operationRequestOutcomeUnknown(feedback.error))} onClick={() => void run("apply")} type="button">{t(submitted && operationRequestOutcomeUnknown(feedback.error) ? "Retry" : "Apply reviewed plan")}</Button></div>
            </>}
            {mode === "none" ? null : submitted && operationRequestOutcomeUnknown(feedback.error) ? <><div role="alert" data-notification-error={feedback.error!.code}><p>{t(requestErrorMessage((feedback.error!).code))}</p><code>{(feedback.error!).code}</code>{feedback.error!.diagnosticId === undefined ? null : <p><code>{feedback.error!.diagnosticId}</code></p>}</div><div className="dialog-actions"><DialogCloseButton variant="text">{t("Close")}</DialogCloseButton></div></> : <MutationFeedback client={client} feedback={feedback} onOperationTerminal={onAccepted === undefined ? () => onChanged?.() : undefined} />}
        </MaterialDialog>
    </ActionSection>;
}

function ActionSection({ children, title }: { children: ReactNode; title: string }) {
    return <section className="action-section"><h2>{title}</h2>{children}</section>;
}

function PlanDialog({ applyDisabled = false, busy, children, onApply, onClose, open, title }: { applyDisabled?: boolean; busy: boolean; children: ReactNode; onApply(): Promise<void>; onClose(): void; open: boolean; title: string }) {
    return <ModalDialog dismissible={!busy} open={open} title={title} onClose={onClose}>
        <PlanReview applyDisabled={applyDisabled} busy={busy} onApply={onApply}>{children}</PlanReview>
    </ModalDialog>;
}

function PlanReview({ applyDisabled, busy, children, onApply, onBack }: {
    applyDisabled?: boolean;
    busy: boolean;
    children: ReactNode;
    onApply(): void;
    onBack?(): void;
}) {
    const { t } = useTranslation();
    return <>{children}<p className="risk-summary">{t("The daemon will revalidate this frozen plan. A stale plan fails instead of being silently replaced.")}</p><div className="dialog-actions"><DialogCloseButton disabled={busy} variant="tonal">{t("Discard plan")}</DialogCloseButton>{onBack === undefined ? null : <Button disabled={busy} onClick={onBack} type="button" variant="text">{t("Back")}</Button>}<Button data-dialog-initial-focus disabled={busy || applyDisabled} onClick={() => void onApply()} type="button">{t("Apply reviewed plan")}</Button></div></>;
}

function ModalDialog({ children, dismissible = true, onClose, open, title }: { children: ReactNode; dismissible?: boolean; onClose(): void; open: boolean; title: string }) {
    return <MaterialDialog dismissible={dismissible} onClose={onClose} open={open} title={title}>{children}</MaterialDialog>;
}

export function MutationFeedback({ client, errorTitle, feedback, onOperationTerminal }: { client: GuiRpcClient; errorTitle?: string; feedback: FeedbackState; onOperationTerminal?(operation: Operation): void }) {
    const { t } = useTranslation();
    if (feedback.error !== undefined) return <div role="alert" data-notification-error={feedback.error.code}><strong>{errorTitle}</strong><p>{t(requestErrorMessage((feedback.error).code))}</p><code>{(feedback.error).code}</code>{feedback.error.diagnosticId === undefined ? null : <p><code>{feedback.error.diagnosticId}</code></p>}</div>;
    if (feedback.operationId !== undefined) return <OperationFollow client={client} onTerminal={onOperationTerminal} operationId={feedback.operationId} />;
    return null;
}

interface AcceptedOperation {
    operationId: string;
    client: GuiRpcClient;
    onSucceeded?(operation: Operation): void | Promise<void>;
    operation?: Operation;
    error?: RpcError;
    progressError?: RpcError;
}

export type AcceptedOperations = ReturnType<typeof useAcceptedOperations>;

// These are only this page's explicitly accepted IDs. Core remains the task history owner.
export function useAcceptedOperations(client: GuiRpcClient) {
    const [accepted, setAccepted] = useState<AcceptedOperation[]>([]);
    const owner = useRef({ client, active: false, seen: new Set<string>(), finished: new Set<string>() });
    if (owner.current.client !== client) owner.current = { client, active: false, seen: new Set(), finished: new Set() };
    const scope = owner.current;
    useEffect(() => {
        scope.active = true;
        setAccepted([]);
        return () => { scope.active = false; };
    }, [scope]);
    const accept = (operationId: string, onSucceeded?: AcceptedOperation["onSucceeded"]) => {
        if (owner.current !== scope || !scope.active || scope.seen.has(operationId)) return;
        if (!canonicalUuid(operationId)) throw { code: "internal_error" };
        scope.seen.add(operationId);
        setAccepted((current) => [...current.filter((item) => item.client === client), { operationId, client, onSucceeded }]);
    };
    const snapshot = (operationId: string) => accepted.find((item) => item.client === client && item.operationId === operationId);
    const follow = (onSucceeded?: () => void) => accepted.filter((item) => item.client === client).map((item) => {
        const update = (operation: Operation) => {
            if (owner.current !== scope || !scope.active || operation.operationId !== item.operationId) return;
            setAccepted((current) => current.map((entry) => entry === item || entry.operationId === item.operationId ? { ...entry, operation } : entry));
        };
        const finish = (operation: Operation) => {
            if (owner.current !== scope || !scope.active || operation.operationId !== item.operationId || scope.finished.has(item.operationId)) return;
            scope.finished.add(item.operationId);
            setAccepted((current) => {
                const next = current.map((entry) => entry.operationId === item.operationId ? { ...entry, operation } : entry);
                const latest = [...next].reverse().find((entry) => scope.finished.has(entry.operationId));
                return next.filter((entry) => !scope.finished.has(entry.operationId) || entry === latest);
            });
            if (operation.state !== "succeeded") return;
            onSucceeded?.();
            void Promise.resolve().then(() => {
                if (owner.current === scope && scope.active) return item.onSucceeded?.(operation);
            }).catch((caught: unknown) => {
                if (owner.current === scope && scope.active) setAccepted((current) => current.map((entry) => entry.operationId === item.operationId ? { ...entry, error: safeError(caught) } : entry));
            });
        };
        return <OperationFollow background client={client} key={item.operationId} onReadError={(progressError) => {
            if (owner.current !== scope || !scope.active) return;
            setAccepted((current) => current.map((entry) => entry.operationId === item.operationId && entry.progressError?.code !== progressError?.code ? { ...entry, progressError } : entry));
        }} onSnapshot={update} onTerminal={finish} operationId={item.operationId} />;
    });
    return { accept, snapshot, follow };
}

export function operationResultProjectId(operation: Operation | undefined): string | undefined {
    if (operation?.state !== "succeeded" || typeof operation.result !== "object" || operation.result === null) return undefined;
    const projectId = (operation.result as { projectId?: unknown }).projectId;
    return canonicalUuid(projectId) ? projectId : undefined;
}

function canonicalUuid(value: unknown): value is string { return typeof value === "string" && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(value); }

export function AcceptedOperationProgress({ operationId, operations }: { operationId: string; operations: AcceptedOperations }) {
    const { t } = useTranslation();
    const events = useCoreEvents();
    const item = operations.snapshot(operationId);
    return <><OperationProgress error={item?.progressError} operation={item?.operation} />
        {item?.progressError === undefined || events === undefined ? null : <Button type="button" variant="text" onClick={() => events.invalidate(`operation:${operationId}`, true)}>{t("Retry")}</Button>}
        {item?.error === undefined ? null : <div role="alert"><p>{t(requestErrorMessage((item.error).code))}</p><code>{(item.error).code}</code>{item.error.diagnosticId === undefined ? null : <p><code>{item.error.diagnosticId}</code></p>}</div>}</>;
}

export function OperationFollow({ background = false, children, client, initialOperation, onReadError, onSnapshot, onTerminal, operationId, title = "Operation" }: {
    background?: boolean;
    children?(operation: Operation | undefined, error: RpcError | undefined): ReactNode;
    client: Pick<GuiRpcClient, "operationGet">;
    initialOperation?: Operation;
    onReadError?(error: RpcError | undefined): void;
    onSnapshot?(operation: Operation): void;
    onTerminal?(operation: Operation): void;
    operationId: string;
    title?: string;
}) {
    const { t } = useTranslation();
    const owner = useRef({ client, operationId, initialOperation });
    if (owner.current.client !== client || owner.current.operationId !== operationId || owner.current.initialOperation !== initialOperation) owner.current = { client, operationId, initialOperation };
    const scope = owner.current;
    const terminalNotice = useRef({ scope, consumed: false });
    if (terminalNotice.current.scope !== scope) terminalNotice.current = { scope, consumed: false };
    const [snapshot, setSnapshot] = useState<{ scope: typeof scope; operation: Operation }>();
    const [error, setError] = useState<{ scope: typeof scope; error: RpcError }>();
    const callbacks = useRef({ onReadError, onSnapshot, onTerminal });
    callbacks.current = { onReadError, onSnapshot, onTerminal };
    const events = useCoreEvents();
    const [retryGeneration, setRetryGeneration] = useState(0);
    useEffect(() => {
        let active = true;
        const initial = initialOperation?.operationId === operationId ? initialOperation : undefined;
        setSnapshot(initial === undefined ? undefined : { scope, operation: initial });
        setError(undefined);
        const accept = (next: Operation | undefined, failure?: RpcError) => {
            if (!active || owner.current !== scope) return;
            if (failure) {
                setError({ scope, error: failure }); callbacks.current.onReadError?.(failure);
                return;
            }
            if (!next) return;
            setSnapshot((previous) => previous?.scope === scope && compareOperation(previous.operation, next) > 0 ? previous : { scope, operation: next });
            setError(undefined); callbacks.current.onReadError?.(undefined); callbacks.current.onSnapshot?.(next);
            if (isTerminal(next.state) && callbacks.current.onTerminal && !terminalNotice.current.consumed && !(initial && isTerminal(initial.state))) {
                terminalNotice.current.consumed = true;
                if (events?.consumeTerminal(operationId) ?? true) callbacks.current.onTerminal(next);
            }
        };
        if (events) {
            const update = () => {
                const entry = events.operationSnapshot(operationId);
                accept(entry.value, entry.error);
            };
            const stop = events.observeOperation(operationId, update, initial);
            update();
            return () => { active = false; stop(); };
        }
        // A locally rendered observer has one initial read; applications supply the shared event entrance.
        if (initial === undefined) void client.operationGet(operationId).then((next) => {
            if (next.operationId !== operationId) throw { code: "internal_error" };
            accept(next);
        }).catch((caught: unknown) => accept(undefined, safeError(caught)));
        return () => { active = false; };
    }, [client, events, initialOperation, operationId, scope, retryGeneration]);
    if (background) return null;
    const visible = snapshot?.scope === scope ? snapshot.operation : initialOperation?.operationId === operationId ? initialOperation : undefined;
    const readError = error?.scope === scope ? error.error : undefined;
    return <>
        {children === undefined ? <OperationProgress error={readError} operation={visible} title={title} /> : children(visible, readError)}
        {readError === undefined ? null : <Button type="button" variant="text" onClick={() => {
            if (events) events.invalidate(`operation:${operationId}`, true); else setRetryGeneration((value) => value + 1);
        }}>{t("Retry")}</Button>}
    </>;
}

function formatWorkBytes(bytes: number) {
    const units = ["B", "KiB", "MiB", "GiB", "TiB"];
    const index = Math.max(0, Math.min(units.length - 1, Math.floor(Math.log2(bytes || 1) / 10)));
    return `${(bytes / 1024 ** index).toFixed(index === 0 ? 0 : 1)} ${units[index]}`;
}

export function OperationProgress({ error, inlineError = true, operation, title = "Operation" }: {
    error?: RpcError;
    inlineError?: boolean;
    operation?: Operation;
    title?: string;
}) {
    const { t } = useTranslation();
    const result = operation && extensionTaskResult(operation);
    const unknown = result?.outcome === "unknown";
    const progress = operation?.progress;
    const percent = unknown ? undefined : progress?.overallPercent;
    const items = progress?.items;
    const events = useCoreEvents();
    const [expandedId, setExpandedId] = useState<string>();
    const expanded = !!operation && expandedId === operation.operationId;
    useEffect(() => {
        if (expanded && expandedId) return events?.observeProgressItems(expandedId);
    }, [events, expanded, expandedId]);
    const terminal = operation && isTerminal(operation.state);
    const waiting = progress?.waitingFor;
    const showCounts = !terminal && (!waiting || waiting === "file_inventory");
    const waitLabel = waiting === "unity" ? t("Waiting for Unity to finish")
        : waiting === "resource_lock" ? t("Waiting for a resource to become available")
        : waiting === "file_inventory" ? t("Counting files and folders")
        : waiting === "extension_backend" ? t("Waiting for extension tasks to finish") : undefined;
    const code = operation?.errorCode ?? "internal_error";
    return <>
        <section className="operation-follow" data-notification-task={operation?.operationId} aria-live="polite" aria-atomic="true" role="status">
            <h3>{t(title)}</h3>
            {operation === undefined ? <p>{t("Reading progress…")}</p> : <>
                <p>
                    <strong>{unknown ? t("Outcome unknown") : t(humanize(operation.state))}</strong>
                    {result && <> · {t(result.source === "extension_report" ? "Extension report" : "Core observation")}</>}
                    {percent !== undefined && ` · ${percent}%`}
                    {!terminal && !result && progress?.phase && ` · ${waitLabel ?? t(humanize(progress.phase))}`}
                    {!terminal && operation.kind === "extensions.invoke" && !progress && ` · ${t("The extension has not reported progress.")}`}
                </p>
                {!unknown && (!terminal || percent !== undefined) && <Progress label={t("{title} progress", { title: t(title) })} max={100} value={percent} />}
                {showCounts && progress?.unit === "bytes" && progress.completed !== undefined && <p>
                    {formatWorkBytes(progress.completed)}{progress.total !== undefined && ` / ${formatWorkBytes(progress.total)}`}
                </p>}
                {showCounts && (progress?.unit === "files" || progress?.unit === "steps" || progress?.unit === "tasks") && progress.completed !== undefined && <p>
                    {t(progress.unit === "files" ? "Files and folders" : progress.unit === "tasks" ? "Subtasks" : "Steps")} · {progress.completed}{progress.total !== undefined && ` / ${progress.total}`}
                </p>}
                {progress?.unit === "tasks" && (events || progress.children) && <div className="package-progress-details" aria-live="off">
                    <Button type="button" variant="text" aria-expanded={expanded} onClick={() => setExpandedId(expanded ? undefined : operation.operationId)}>
                        {t(expanded ? "Hide subtasks" : "Show subtasks")}
                    </Button>
                    {expanded && !progress.children && !error && <p>{t("Reading progress…")}</p>}
                    {expanded && progress.children && <ul>{progress.children.map((child) => <li key={child.id}>
                        <span>{child.title}</span><span>{child.percent !== undefined ? `${child.percent}%`
                            : child.completed === undefined ? t("pending")
                            : child.unit === "bytes" ? formatWorkBytes(child.completed)
                            : `${t(child.unit === "files" ? "Files and folders" : "Steps")} · ${child.completed}`}</span>
                    </li>)}</ul>}
                </div>}
                {showCounts && progress?.unit === "packages" && progress.completed !== undefined && progress.total !== undefined && <p>
                    {t("{ready} of {total} packages ready", { ready: progress.completed, total: progress.total })}
                    {progress.packageActivity && (["downloading", "verifying", "extracting"] as const).map((stage) => {
                        const count = progress.packageActivity?.[stage] ?? 0;
                        return count > 0 ? ` · ${t(stage)} ${count}` : null;
                    })}
                </p>}
                {progress?.unit === "packages" && !!progress.total && (events || items) && <div className="package-progress-details" aria-live="off">
                    <Button type="button" variant="text" aria-expanded={expanded} onClick={() => setExpandedId(expanded ? undefined : operation.operationId)}>
                        {t(expanded ? "Hide package progress" : "Show package progress")}
                    </Button>
                    {expanded && !items && !error && <p>{t("Reading progress…")}</p>}
                    {expanded && items && <ul>{items.map((item) => <li key={item.packageId}>
                        <span>{item.packageId}</span><span>{t(item.stage)} · {item.percent}%</span>
                    </li>)}</ul>}
                </div>}
            </>}
            {error && inlineError && <p>{t("Progress is temporarily unavailable. ALCOMD will keep following the same task.")}</p>}
        </section>
        {operation?.state !== "failed" ? null : <div role="alert">
            {!unknown && <strong>{t("Operation failed")}</strong>}
            <p>{unknown ? t("Core could not confirm whether the extension finished. Check for changes before running this task again.")
                : result?.outcome === "failed" ? t("The extension reported that this task failed.") : t(requestErrorMessage(code))}</p>
            <code>{code}</code>
            {operation.diagnosticId === undefined ? null : <p><code>{operation.diagnosticId}</code></p>}
        </div>}
    </>;
}

function safeError(caught: unknown): RpcError {
    if (typeof caught === "object" && caught !== null && "code" in caught && typeof caught.code === "string") {
        return { code: caught.code, message: "The request could not be completed.", ...("diagnosticId" in caught && typeof caught.diagnosticId === "string" ? { diagnosticId: caught.diagnosticId } : {}) };
    }
    return { code: "internal_error", message: "The request could not be completed." };
}

function humanize(value: string): string { return value.replaceAll("_", " "); }
function packageErrorMessage(error: RpcError): string {
    if (["package_duplicate_id", "package_local_conflict", "package_dependency_conflict"].includes(error.code)) return requestErrorMessage(error.code);
    if (["plan_stale", "project_revision_conflict", "resource_revision_conflict", "revision_conflict"].includes(error.code)) {
        return "This project changed while the package changes were being prepared. Refresh the package list and try again.";
    }
    if (["package_not_found", "package_source_changed", "repository_revision_conflict"].includes(error.code)) {
        return "The package information changed or is no longer available. Refresh the package list and try again.";
    }
    if (error.code === "package_not_installed") {
        return "This package is not currently installed in the project.";
    }
    if (error.code === "package_source_ambiguous") {
        return "More than one source provides this package version. Choose a source and try again.";
    }
    if (error.code === "package_intent_conflict") {
        return "The selected package actions conflict. Review the selection and try again.";
    }
    return "ALCOMD could not complete the package changes. Try again.";
}
function shortValue(value: string): string { return value.length <= 28 ? value : `${value.slice(0, 20)}…${value.slice(-8)}`; }
function isTerminal(state: string): boolean { return ["succeeded", "failed", "cancelled"].includes(state); }
