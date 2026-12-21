import { useGuiWrite } from "./gui-write-attempt";
import { requestErrorMessage } from "./request-errors";
import type { ClientCatalogKind, IntegrationSettings, RpcError } from "@alcomd/sdk";
import { Suspense, use, useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { StorageDirectoryConflictError, UnityHubConflictError, type SettingsAutosave } from "./settings-autosave";

import type { NetworkProxy, OfficialSettings, SettingsGetResult, SettingsLocale, UnityInstallation } from "./core-models";
import type { GuiRpcClient } from "./rpc";
import { normalizeRequestError } from "./request-errors";
import { useTranslation } from "./i18n";
import { MutationFeedback, OperationFollow, useActionScope } from "./CoreActions";
import { capabilities, capabilityUnavailableTitle, useCapability } from "./capabilities";
import { DesktopList, TableLoading } from "./DesktopList";
import { BusyIndicator, Button, LoadingButton, Checkbox, Dialog, DialogCloseButton, PathField, Progress, SegmentedButtons, Select, TextField } from "./Material";
import { UtilityWorkspace } from "./UtilityWorkspace";
import { LoadingState } from "./LoadingState";
import { primePageRead, type PageReadResult, type PageReadScope } from "./PageRead";
import { navigationLabels } from "./navigation-labels";
import { ThemeControls, themePreferences } from "./ThemeControls";
import { displayPath } from "./display-path";
import { unityInstallationSourceLabel } from "./unity-installation-source";
import { UnityDefaultArgumentsSettings } from "./UnityDefaultArgumentsSettings";
import { ClientCatalogSettings } from "./ClientCatalogSettings";
import { backupCompressionOptions } from "./backup-compression";
import { SettingsResetBoundary, SettingsResetButton, isSettingsResetTrigger, useSettingsResetPending } from "./SettingsResetButton";
import { useCoreEvents, useCoreInvalidation } from "./core-events-ui";
import { SettingsSection } from "./SettingsSection";
import { settingsPaths, type SettingsCategory } from "./workspace-paths";
import { readDesktopAssociations, refreshDesktopAssociations, readSettingsAssociations, readSettingsClients, type AssociationHandler, type DesktopAssociation,
    type DesktopAssociations, type SettingsAssociationsRead, type SettingsClientsRead } from "./settings-reads";
import { invoke, isTauri } from "@tauri-apps/api/core";

interface SettingsWorkspaceProps {
    client: GuiRpcClient;
    category: SettingsCategory;
    navigate(path: string): void;
    read: PageReadScope;
    settingsWriter: SettingsAutosave;
    onApplied(value: SettingsGetResult): void;
    restartOnboarding?(): Promise<void>;
}

export function SettingsWorkspace({ client, category, navigate, read, settingsWriter, onApplied, restartOnboarding }: SettingsWorkspaceProps) {
    const { t } = useTranslation();
    const load = useCallback(() => client.settingsGet(), [client]);
    const canReadUnity = useCapability(capabilities.unityRead);
    const canReadCatalog = useCapability(capabilities.clientCatalog);
    const canManageProjects = useCapability(capabilities.projectsRegistry);
    const associations = category === "associations"
        ? primePageRead(read, "settings.associations", () => readSettingsAssociations(client, canReadUnity)) : undefined;
    const clients = category === "clients"
        ? primePageRead(read, "settings.clients", () => readSettingsClients(client, canReadCatalog)) : undefined;
    const [unityGeneration, setUnityGeneration] = useState(0);
    const [projectReset, setProjectReset] = useState(0);
    const [backupReset, setBackupReset] = useState(0);
    const [projectDirty, setProjectDirty] = useState(false);
    const [backupDirty, setBackupDirty] = useState(false);
    const saving = useSyncExternalStore(settingsWriter.subscribe, settingsWriter.getSnapshot);
    return (
        <SettingsResetBoundary><UtilityWorkspace title={t(navigationLabels.settings)} load={load}
            tools={() => saving.failed ? <Button disabled={saving.saving} onClick={() => void settingsWriter.retry()} type="button" variant="text">{t("Retry saving settings")}</Button> : null} navigation={
            <nav className="resource-navigation" aria-label={t("Settings sections")}>
                <SegmentedButtons preload label={t("Settings sections")} value={settingsPaths[category]} onChange={navigate}
                    options={[
                        { value: settingsPaths.general, label: t("General") },
                        { value: settingsPaths.associations, label: t("Associations") },
                        { value: settingsPaths.appearance, label: t("Appearance") },
                        { value: settingsPaths.clients, label: t("Clients") }
                    ]} />
            </nav>
        }>
            {(snapshot) => {
                const settings = saving.settings ?? snapshot.settings;
                const accepted = saving.accepted ?? snapshot;
                return (
                <div className="settings-workspace">
                    <SettingsSection title={t("Projects")} hidden={category !== "general"} actions={<SettingsResetButton title={t("Projects")} disabled={!canManageProjects || saving.saving || saving.failed || (!projectDirty && settings.paths.projectDirectory === null && settings.projects.autoDiscover)} onRestore={async () => {
                        await settingsWriter.restoreDefaults({ paths: { projectDirectory: null }, projects: { autoDiscover: true } },
                            { paths: { projectDirectory: accepted.settings.paths.projectDirectory }, projects: { autoDiscover: accepted.settings.projects.autoDiscover } });
                        setProjectReset((value) => value + 1);
                    }} />}>
                        <StorageDirectoryRow key={projectReset} client={client} settingsWriter={settingsWriter} snapshot={snapshot} directoryKey="projectDirectory" label={t("Default project location")} onDirtyChange={setProjectDirty} />
                        <Checkbox checked={settings.projects.autoDiscover} disabled={!canManageProjects} label={t("Automatically add projects from the default location")}
                            onChange={(autoDiscover) => settingsWriter.change({ projects: { autoDiscover } })} />
                    </SettingsSection>
                    <SettingsSection title={t("Backups")} hidden={category !== "general"} actions={<SettingsResetButton title={t("Backups")} disabled={saving.saving || saving.failed || (!backupDirty && settings.paths.backupDirectory === null && settings.backups.compressionMode === "level5" && settings.backups.includeVpmPackages && !settings.backups.includeLibrary)} onRestore={async () => {
                        await settingsWriter.restoreDefaults({ paths: { backupDirectory: null }, backups: { compressionMode: "level5", includeVpmPackages: true, includeLibrary: false } },
                            { paths: { backupDirectory: accepted.settings.paths.backupDirectory }, backups: { ...accepted.settings.backups } });
                        setBackupReset((value) => value + 1);
                    }} />}>
                        <StorageDirectoryRow key={backupReset} client={client} settingsWriter={settingsWriter} snapshot={snapshot} directoryKey="backupDirectory" label={t("Default backup location")} onDirtyChange={setBackupDirty} />
                        <div className="settings-row">
                            <label htmlFor="settings-backup-compression">{t("Default compression")}</label>
                            <Select id="settings-backup-compression" label={t("Default compression")} value={settings.backups.compressionMode}
                                onChange={(compressionMode) => settingsWriter.change({ backups: { compressionMode: compressionMode as OfficialSettings["backups"]["compressionMode"] } })}
                                options={backupCompressionOptions(t)} />
                        </div>
                        <Checkbox checked={settings.backups.includeVpmPackages} label={t("Keep packages by default")}
                            onChange={(includeVpmPackages) => settingsWriter.change({ backups: { includeVpmPackages } })} />
                        <Checkbox checked={settings.backups.includeLibrary} label={t("Keep Library cache by default")}
                            onChange={(includeLibrary) => settingsWriter.change({ backups: { includeLibrary } })} />
                    </SettingsSection>
                    {category === "general" && restartOnboarding !== undefined && <OnboardingSettings restart={restartOnboarding}
                        disabled={saving.saving || saving.failed || projectDirty || backupDirty} />}
                    <Suspense fallback={<SettingsSection title={t("Desktop associations")}><Progress label={t("Loading")} /></SettingsSection>}>
                        {associations && <DesktopAssociationSections client={client} initialRead={associations}
                            preferences={settings.integrations}
                            acceptedPreferences={accepted.settings.integrations}
                            disabled={saving.saving || saving.failed}
                            onChange={(key, enabled) => settingsWriter.change({ integrations: { [key]: enabled } })} />}
                    </Suspense>
                    <div className="settings-unity-group" role="group" aria-label="Unity" hidden={category !== "associations"}>
                        <UnityHubSettingsSection client={client} settingsWriter={settingsWriter} snapshot={snapshot} onInstallationsChanged={() => setUnityGeneration((value) => value + 1)} />
                        <Suspense fallback={<SettingsSection title={t("Unity installations")}><TableLoading label={t("Unity installations")} deadline={read.deferUntil} columns={[{ key: "version", header: t("Version"), width: "20%" }, { key: "path", header: t("Path"), className: "settings-path" }, { key: "source", header: t("Source"), width: 160 }]} /></SettingsSection>}>
                            {associations && <UnitySettingsSection client={client} initialRead={associations} externalGeneration={unityGeneration} />}
                        </Suspense>
                        <UnityDefaultArgumentsSettings settingsWriter={settingsWriter} snapshot={snapshot} />
                    </div>
                    <SettingsSection title={t("Product updates")} hidden={category !== "general"}>
                        <div className="settings-row">
                            <label htmlFor="settings-update-source">{t("Update download source")}</label>
                            <Select id="settings-update-source" label={t("Update download source")}
                                value={settings.updateSource ?? "officialOnly"}
                                disabled={saving.failed}
                                onChange={(value) => {
                                    if (value === "officialOnly" || value === "preferOfficial" || value === "preferMirror") {
                                        settingsWriter.change({ updateSource: value });
                                    }
                                }}
                                options={[
                                    { value: "officialOnly", label: t("Official source only") },
                                    { value: "preferOfficial", label: t("Prefer official source") },
                                    { value: "preferMirror", label: t("Prefer Gitee mirror") },
                                ]} />
                        </div>
                    </SettingsSection>
                    <NetworkProxySettings hidden={category !== "general"} proxy={accepted.settings.network.proxy}
                        settingsWriter={settingsWriter} disabled={saving.saving || saving.failed} />
                    {category === "general" && <LocalDataSettings disabled={saving.saving || saving.failed || projectDirty || backupDirty} />}
                    <SettingsEditor category={category} settingsWriter={settingsWriter} snapshot={snapshot} onApplied={onApplied} />
                    <Suspense fallback={<SettingsSection title={t("Native clients")}><Progress label={t("Loading")} /></SettingsSection>}>
                        {clients && <ClientsPanel kind="native" client={client} initialRead={clients} />}
                    </Suspense>
                    <Suspense fallback={<SettingsSection title={t("AI clients")}><Progress label={t("Loading")} /></SettingsSection>}>
                        {clients && <ClientsPanel kind="ai" client={client} initialRead={clients} />}
                    </Suspense>
                </div>
                );
            }}
        </UtilityWorkspace></SettingsResetBoundary>
    );
}

function LocalDataSettings({ disabled }: { disabled: boolean }) {
    const { t } = useTranslation();
    const origin = useRef<HTMLElement>(null);
    const pending = useRef(false);
    const [open, setOpen] = useState(false);
    const [busy, setBusy] = useState(false);
    const [failure, setFailure] = useState<"busy" | "overlap" | "failed">();

    async function deleteAndRestart() {
        if (disabled || pending.current) return;
        pending.current = true;
        setBusy(true);
        setFailure(undefined);
        try {
            await invoke("gui_clear_local_data_and_restart", {
                failureMessage: t("Some data may already be deleted. Check file access and try again."),
            });
        } catch (error) {
            setFailure(error === "busy" || error === "overlap" ? error : "failed");
            pending.current = false;
            setBusy(false);
        }
    }

    return <SettingsSection title={t("Application maintenance")}>
        <div className="action-row">
            <Button ref={origin} type="button" variant="tonal" disabled={disabled} aria-haspopup="dialog"
                onClick={() => { setFailure(undefined); setOpen(true); }}>{t("Delete local app data and restart…")}</Button>
        </div>
        <Dialog open={open} title={t("Delete local app data and restart?")} returnFocus={origin} dismissible={!busy}
            onClose={() => { setOpen(false); if (failure) window.location.reload(); }}>
            <p>{t("This permanently deletes your settings, history, caches, templates, installed extensions and their data. Export templates you want to keep first. Unity projects and project backups are kept.")}</p>
            <p>{t("The app will restart automatically and open the setup guide.")}</p>
            {busy && <Progress label={t("Deleting local app data and restarting…")} />}
            {failure === "busy" && <p role="alert">{t("Close other clients and wait for running tasks to finish, then try again.")}</p>}
            {failure === "overlap" && <p role="alert">{t("Move projects and backups outside the app data folders and check your saved paths before trying again.")}</p>}
            {failure === "failed" && <p role="alert">{t("Some data may already be deleted. Check file access and try again.")}</p>}
            <div className="dialog-actions">
                <DialogCloseButton variant="text" autoFocus disabled={busy}>{t("Cancel")}</DialogCloseButton>
                <Button type="button" disabled={busy || disabled} onClick={() => void deleteAndRestart()}>{t("Delete and restart")}</Button>
            </div>
        </Dialog>
    </SettingsSection>;
}

function OnboardingSettings({ restart, disabled }: { restart(): Promise<void>; disabled: boolean }) {
    const { t } = useTranslation();
    const origin = useRef<HTMLElement>(null);
    const pending = useRef(false);
    const [open, setOpen] = useState(false);
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState(false);

    async function confirm() {
        if (disabled || pending.current) return;
        pending.current = true;
        setBusy(true);
        setFailed(false);
        try {
            await restart();
        } catch {
            setFailed(true);
        } finally {
            pending.current = false;
            setBusy(false);
        }
    }

    return <SettingsSection title={t("Setup guide")}>
        <div className="action-row">
            <Button ref={origin} type="button" variant="tonal" disabled={disabled} aria-haspopup="dialog"
                onClick={() => { setFailed(false); setOpen(true); }}>{t("Review setup guide")}</Button>
        </div>
        <Dialog open={open} title={t("Restart setup?")} returnFocus={origin} dismissible={!busy} onClose={() => setOpen(false)}>
            <p>{t("Reset your setup progress and return to the welcome page.")}</p>
            {failed && <p role="alert">{t("Could not reset setup progress. Try again.")}</p>}
            <div className="dialog-actions">
                <DialogCloseButton variant="text" autoFocus disabled={busy}>{t("Cancel")}</DialogCloseButton>
                <Button type="button" disabled={busy || disabled} onClick={() => void confirm()}>{t("Restart setup")}</Button>
            </div>
        </Dialog>
    </SettingsSection>;
}

interface ClientsPanelProps {
    kind: ClientCatalogKind;
    client: GuiRpcClient;
    initialRead: Promise<PageReadResult<SettingsClientsRead>>;
}

function ClientsPanel({ kind, client, initialRead }: ClientsPanelProps) {
    const initial = use(initialRead);
    const result = initial.kind === "ready" ? use(initial.value[kind]) : { status: "rejected", reason: initial.error } as const;
    return <ClientCatalogSettings kind={kind} client={client} initial={result} />;
}

function NetworkProxySettings({ hidden, proxy, settingsWriter, disabled }: {
    hidden: boolean; proxy: NetworkProxy; settingsWriter: SettingsAutosave; disabled: boolean;
}) {
    const { t } = useTranslation();
    const [draft, setDraft] = useState<NetworkProxy>();
    const [error, setError] = useState<RpcError>();
    const selected = draft ?? proxy;
    const save = async (next: NetworkProxy) => {
        setDraft(next);
        setError(undefined);
        try {
            await settingsWriter.saveNetworkProxy(next, proxy);
            setDraft(undefined);
        } catch (cause) {
            setError(normalizeRequestError(cause));
        }
    };
    const select = (mode: string) => {
        setError(undefined);
        if (mode === "custom") {
            setDraft({ mode, url: proxy.mode === "custom" ? proxy.url : "" });
        } else if (mode === "system" || mode === "direct") {
            void save({ mode });
        }
    };
    return <SettingsSection title={t("Network")} hidden={hidden}>
        <div className="settings-row">
            <label htmlFor="settings-network-proxy">{t("Global proxy")}</label>
            <Select id="settings-network-proxy" label={t("Global proxy")} value={selected.mode}
                disabled={disabled} onChange={select} options={[
                    { value: "system", label: t("Follow system proxy") },
                    { value: "direct", label: t("Do not use a proxy") },
                    { value: "custom", label: t("Custom proxy") },
                ]} />
        </div>
        {selected.mode === "custom" ? <form className="settings-row settings-proxy-row" onSubmit={(event) => {
            event.preventDefault();
            if (!disabled && selected.url.trim() !== "") void save({ mode: "custom", url: selected.url.trim() });
        }}>
            <TextField label={t("Proxy address")} value={selected.url} maxLength={2048}
                supportingText={t("Enter an HTTP or HTTPS proxy address, such as http://127.0.0.1:7890.")}
                disabled={disabled} onInput={(url) => { setDraft({ mode: "custom", url }); setError(undefined); }} />
            <Button type="submit" disabled={disabled || selected.url.trim() === "" ||
                (proxy.mode === "custom" && selected.url === proxy.url && error === undefined)}>{t("Save")}</Button>
        </form> : error === undefined ? null :
            <Button type="button" disabled={disabled} onClick={() => void save(selected)}>{t("Retry")}</Button>}
    </SettingsSection>;
}

function DesktopAssociationSections({ client, initialRead, preferences, acceptedPreferences, disabled, onChange }: {
    client: GuiRpcClient;
    initialRead: Promise<PageReadResult<SettingsAssociationsRead>>;
    preferences: IntegrationSettings;
    acceptedPreferences: IntegrationSettings;
    disabled: boolean;
    onChange(key: keyof IntegrationSettings, enabled: boolean): void;
}) {
    const { t } = useTranslation();
    const desktop = isTauri();
    const initial = use(initialRead);
    const initialDesktop = initial.kind === "ready" ? use(initial.value.desktop) : undefined;
    const [snapshot, setSnapshot] = useState<DesktopAssociations | undefined>(initialDesktop?.status === "fulfilled" ? initialDesktop.value : undefined);
    const [readFailed, setReadFailed] = useState(initial.kind === "error" || initialDesktop?.status === "rejected");
    const [feedback, setFeedback] = useState("");
    const [busy, setBusy] = useState(false);
    const observedPreference = useRef(acceptedPreferences);
    const pendingDefaults = useRef(new Set<string>());
    const current = useActionScope(client, desktop);
    const latestRead = useRef(0);
    const reconcilePending = useRef(false);
    const refresh = useCallback(async (reconcile: boolean, force = false, defaultIds: string[] = []) => {
        if (reconcilePending.current) return;
        const read = ++latestRead.current;
        if (reconcile) {
            reconcilePending.current = true;
            setBusy(true);
            setFeedback("");
        }
        try {
            const result = reconcile ? await refreshDesktopAssociations(force, defaultIds) : { snapshot: await readDesktopAssociations(), registrationFailed: false };
            if (!current() || latestRead.current !== read) return;
            setSnapshot(result.snapshot);
            setReadFailed(false);
            if (result.registrationFailed) setFeedback(defaultIds.length
                ? "Could not request the default app change." : "Could not update desktop associations.");
        } catch {
            if (!current() || latestRead.current !== read) return;
            setReadFailed(true);
        } finally {
            if (reconcile) {
                reconcilePending.current = false;
                if (current()) setBusy(false);
            }
        }
    }, [current]);
    useEffect(() => {
        if (!desktop || busy) return;
        const previous = observedPreference.current;
        observedPreference.current = acceptedPreferences;
        const changed = Object.entries(associationPreferences).filter(([, key]) =>
            (previous[key] !== false) !== (acceptedPreferences[key] !== false));
        if (!changed.length) return;
        const requested = changed.flatMap(([id, key]) =>
            pendingDefaults.current.delete(id) && acceptedPreferences[key] !== false ? [id] : []);
        void refresh(true, false, requested);
    }, [acceptedPreferences, busy, desktop, refresh]);
    const changeRegistration = (id: string, enabled: boolean) => {
        const key = associationPreferences[id];
        if (key === undefined) return;
        if (enabled) pendingDefaults.current.add(id);
        else pendingDefaults.current.delete(id);
        onChange(key, enabled);
    };
    const makeDefault = (id: string, manageable: boolean) => {
        const key = associationPreferences[id];
        if (key === undefined) return;
        if (manageable && acceptedPreferences[key] === false) {
            changeRegistration(id, true);
        } else {
            void refresh(true, false, [id]);
        }
    };
    useEffect(() => {
        if (!desktop) return;
        const focused = () => { void refresh(false); };
        window.addEventListener("focus", focused);
        return () => window.removeEventListener("focus", focused);
    }, [desktop, refresh]);
    const openDefaultApps = async () => {
        setFeedback("");
        try {
            await invoke("gui_open_default_apps_settings");
        } catch {
            setFeedback("Default apps settings could not be opened.");
        }
    };

    if (!desktop) return <SettingsSection title={t("Desktop associations")}>
        <p className="field-hint">{t("Desktop association status is available in the desktop app.")}</p>
    </SettingsSection>;

    const systemOnly = snapshot !== undefined && [...snapshot.protocols, ...snapshot.files].every((entry) => !entry.manageable);
    return <>
        <SettingsSection title={t("Link protocols")} actions={<>
            {!systemOnly || !snapshot?.canOpenDefaultApps ? <Button disabled={disabled || busy} onClick={() => void refresh(true, true)} type="button" variant="text">{t("Refresh")}</Button> : null}
            {snapshot?.canOpenDefaultApps ? <Button onClick={() => void openDefaultApps()} type="button" variant="text">{t("Open default apps settings")}</Button> : null}
        </>}>
            {snapshot === undefined ? (readFailed
                ? <p role="alert">{t("Desktop association status could not be read.")}</p>
                : <p role="status">{t("Checking desktop associations…")}</p>)
                : <AssociationList entries={snapshot.protocols} preferences={preferences} disabled={disabled || busy} onChange={changeRegistration} onDefault={makeDefault} />}
            {readFailed && snapshot !== undefined ? <p role="alert">{t("Desktop association status could not be read.")}</p> : null}
            {feedback === "" ? null : <p role="alert">{t(feedback)}</p>}
        </SettingsSection>
        <SettingsSection title={t("File associations")}>
            {snapshot === undefined ? null : <AssociationList entries={snapshot.files} preferences={preferences} disabled={disabled || busy} onChange={changeRegistration} onDefault={makeDefault} />}
        </SettingsSection>
    </>;
}

const associationPreferences: Record<string, keyof IntegrationSettings> = {
    alcomd: "handleAlcomdLinks",
    vcc: "handleVccLinks",
    alcom: "handleAlcomLinks",
    repositoryList: "handleRepositoryLists",
    template: "handleTemplates",
    extension: "handleExtensionPackages",
    alcomRepositoryList: "handleAlcomRepositoryLists",
    alcomTemplate: "handleAlcomTemplates",
};

function AssociationList({ entries, preferences, disabled, onChange, onDefault }: {
    entries: DesktopAssociation[];
    preferences: IntegrationSettings;
    disabled: boolean;
    onChange(id: string, enabled: boolean): void;
    onDefault(id: string, manageable: boolean): void;
}) {
    const { t } = useTranslation();
    const labels: Record<string, string> = {
        alcom: t("ALCOM (vrc-get)"),
        repositoryList: t("Repository list"),
        template: t("Project template"),
        extension: t("Extension package"),
        alcomRepositoryList: t("ALCOM repository list"),
        alcomTemplate: t("ALCOM project template")
    };
    const handlers: Record<AssociationHandler, string> = {
        alcomd: t("ALCOMD is the default"),
        other: t("Another app is the default"),
        none: t("No default app"),
        unknown: t("Default app could not be verified")
    };
    return <dl className="settings-association-list" aria-live="polite">
        {entries.map(({ id, value, handler, registered, manageable }) => {
            const key = associationPreferences[id];
            return <div className="settings-row" key={id}>
                <dt><Checkbox checked={manageable && key !== undefined ? preferences[key] !== false : registered === true}
                    disabled={disabled || !manageable || key === undefined} label={labels[id] === undefined ? value : `${labels[id]} ${value}`}
                    onChange={key === undefined ? undefined : (enabled) => onChange(id, enabled)} /></dt>
                <dd>
                    <div><span>{handlers[handler]}</span>
                    {registered == null ? null : <small>{registered ? t("ALCOMD is registered") : t("ALCOMD is not registered")}</small>}
                    {manageable ? null : <small>{t("Managed outside ALCOMD")}</small>}</div>
                    <Button type="button" variant="text" disabled={disabled || key === undefined}
                        onClick={() => onDefault(id, manageable)}>{t("Set as default")}</Button>
                </dd>
            </div>;
        })}
    </dl>;
}

type UnityHubIntent = { path: string | null; previousPath: string | null; origin: "select" | "auto" | "edit" };
type UnityHubAction = { kind: "select" | "auto" | "retry" } | { kind: "edit"; trigger: "enter" | "blur" };

export function StorageDirectoryRow({ client, settingsWriter, snapshot, directoryKey, label, onDirtyChange, onBusyChange }: {
    client: GuiRpcClient; settingsWriter: SettingsAutosave; snapshot: SettingsGetResult;
    directoryKey: keyof OfficialSettings["paths"]; label: string; onDirtyChange(dirty: boolean): void;
    onBusyChange?(busy: boolean): void;
}) {
    const { t } = useTranslation();
    const resetting = useSettingsResetPending();
    const state = useSyncExternalStore(settingsWriter.subscribe, settingsWriter.getSnapshot);
    const accepted = state.accepted ?? snapshot;
    const acceptedRef = useRef(accepted);
    acceptedRef.current = accepted;
    const [draft, setDraft] = useState(accepted.directories[directoryKey]);
    const edit = useRef({ dirty: false, previousPath: accepted.settings.paths[directoryKey], value: draft });
    const [busy, setBusy] = useState(false);
    const [invalid, setInvalid] = useState(false);
    const [pending, setPending] = useState<{ path: string; previousPath: string | null }>();
    const generation = useRef(0);
    const guard = useRef(false);
    const failedEdit = useRef<string | undefined>(undefined);
    const reset = (value: SettingsGetResult, preserveFailed = false) => {
        const desired = preserveFailed ? state.settings?.paths[directoryKey] : undefined;
        const path = desired ?? value.directories[directoryKey];
        edit.current = { dirty: desired !== undefined && desired !== value.settings.paths[directoryKey], value: path, previousPath: value.settings.paths[directoryKey] };
        setDraft(path);
    };
    useEffect(() => {
        reset(acceptedRef.current, state.failed);
        setBusy(false); setInvalid(false); setPending(undefined); failedEdit.current = undefined;
        return () => { generation.current += 1; guard.current = false; };
    }, [client, settingsWriter, directoryKey]);
    useEffect(() => {
        if (pending !== undefined && accepted.settings.paths[directoryKey] !== pending.previousPath) {
            reset(accepted); setPending(undefined); setInvalid(false); failedEdit.current = undefined;
        } else if (!edit.current.dirty) reset(accepted, state.failed);
    }, [accepted, state.failed, state.settings]);
    useEffect(() => { onDirtyChange(edit.current.dirty); }, [draft, accepted, state.failed, state.settings, onDirtyChange]);
    useEffect(() => { onBusyChange?.(busy); return () => onBusyChange?.(false); }, [busy, onBusyChange]);
    const save = async (action: "select" | "edit" | "retry", blur = false) => {
        if (guard.current || (state.saving && action !== "edit")) return;
        if (action === "edit" && (!edit.current.dirty || blur && edit.current.value === failedEdit.current)) return;
        let intent = action === "retry" ? pending : action === "edit" ? { path: edit.current.value, previousPath: edit.current.previousPath } : undefined;
        if (intent?.path.length === 0) { setInvalid(true); return; }
        guard.current = true;
        const request = generation.current;
        setBusy(true);
        try {
            if (action === "select") {
                const path = await client.selectDirectory(edit.current.value || acceptedRef.current.directories[directoryKey]);
                if (request !== generation.current || path === undefined) return;
                intent = { path, previousPath: acceptedRef.current.settings.paths[directoryKey] };
            }
            if (intent === undefined) return;
            setPending(intent);
            const result = await settingsWriter.saveDirectory(directoryKey, intent.path, intent.previousPath);
            if (request !== generation.current) return;
            reset(result); setInvalid(false); setPending(undefined); failedEdit.current = undefined;
        } catch (caught: unknown) {
            if (request !== generation.current) return;
            if (action === "edit") failedEdit.current = intent?.path;
            if (caught instanceof StorageDirectoryConflictError) {
                reset(acceptedRef.current);
                setPending(undefined);
                setInvalid(false);
            } else if (intent !== undefined) {
                setInvalid(true);
            }
        } finally {
            if (request === generation.current) { guard.current = false; setBusy(false); }
        }
    };
    return <div className="settings-directory" onBlur={(event) => {
        if (resetting?.current || isSettingsResetTrigger(event.relatedTarget)) return;
        let target: EventTarget | null = event.relatedTarget;
        while (target instanceof Node) {
            if (event.currentTarget.contains(target)) return;
            const root = target.getRootNode();
            target = root instanceof ShadowRoot ? root.host : null;
        }
        void save("edit", true);
    }}>
        <div className="settings-path-row">
            <PathField id={`settings-${directoryKey}`} label={label} error={invalid} readOnly={busy} value={draft}
                onInput={(value) => {
                    if (!edit.current.dirty) edit.current.previousPath = acceptedRef.current.settings.paths[directoryKey];
                    const acceptedPath = acceptedRef.current.directories[directoryKey];
                    if (value === displayPath(acceptedPath)) value = acceptedPath;
                    edit.current.value = value;
                    edit.current.dirty = value !== acceptedPath;
                    setDraft(value); setInvalid(false); failedEdit.current = undefined;
                }} onKeyDown={(event) => {
                    if (event.key === "Escape") {
                        if (state.failed) settingsWriter.change({ paths: { [directoryKey]: acceptedRef.current.settings.paths[directoryKey] } });
                        event.preventDefault(); event.stopPropagation(); reset(acceptedRef.current);
                        setInvalid(false); setPending(undefined); failedEdit.current = undefined;
                    } else if (event.key === "Enter" && !event.nativeEvent.isComposing && event.keyCode !== 229) {
                        event.preventDefault(); void save("edit");
                    }
                }} />
            <Button softDisabled={busy || state.saving} onClick={() => void save(invalid && pending !== undefined ? "retry" : "select")} type="button">{t(invalid && pending !== undefined ? "Retry" : "Select")}</Button>
        </div>
    </div>;
}

export function UnityHubSettingsSection({ client, settingsWriter, snapshot, onInstallationsChanged, onBusyChange, onDirtyChange }: {
    client: GuiRpcClient; settingsWriter: SettingsAutosave; snapshot: SettingsGetResult; onInstallationsChanged?(): void;
    onBusyChange?(busy: boolean): void; onDirtyChange?(dirty: boolean): void;
}) {
    const { t } = useTranslation();
    const events = useCoreEvents();
    const refreshInstallations = useGuiWrite(events?.client ?? client);
    const resetting = useSettingsResetPending();
    const state = useSyncExternalStore(settingsWriter.subscribe, settingsWriter.getSnapshot);
    const accepted = state.accepted ?? snapshot;
    const acceptedRef = useRef(accepted);
    acceptedRef.current = accepted;
    const manageUnity = useCapability(capabilities.unityManage);
    const canOpenHub = useCapability(capabilities.unityHubOpen);
    const canDownload = useCapability(capabilities.desktopActions);
    const [busy, setBusy] = useState(false);
    const [invalid, setInvalid] = useState(false);
    const [pending, setPending] = useState<UnityHubIntent>();
    const [draft, setDraft] = useState(accepted.unityHub.path ?? accepted.settings.unity.hubPath ?? "");
    const edit = useRef({ value: draft, display: draft, previousPath: accepted.settings.unity.hubPath, dirty: false });
    const failedEdit = useRef<string | undefined>(undefined);
    const group = useRef<HTMLElement>(null);
    const guard = useRef(false);
    const active = useRef(true);
    const generation = useRef(0);
    const resetDraft = (value: SettingsGetResult) => {
        const path = value.unityHub.path ?? value.settings.unity.hubPath ?? "";
        edit.current = { value: path, display: displayPath(path), previousPath: value.settings.unity.hubPath, dirty: false };
        setDraft(path);
    };
    useEffect(() => {
        active.current = true;
        setBusy(false);
        setInvalid(false);
        setPending(undefined);
        failedEdit.current = undefined;
        resetDraft(acceptedRef.current);
        return () => { active.current = false; generation.current += 1; guard.current = false; };
    }, [client, settingsWriter]);
    useEffect(() => {
        if (!edit.current.dirty) resetDraft(accepted);
    }, [accepted]);
    useEffect(() => { onBusyChange?.(busy); return () => onBusyChange?.(false); }, [busy, onBusyChange]);
    useEffect(() => { onDirtyChange?.(edit.current.dirty); }, [draft, accepted, onDirtyChange]);

    const run = async (action: UnityHubAction) => {
        if (!active.current || guard.current || state.failed || (state.saving && action.kind !== "edit")) return;
        if (action.kind === "edit" && !edit.current.dirty) return;
        if (action.kind === "edit" && action.trigger === "blur" && edit.current.value === failedEdit.current) return;
        let intent = action.kind === "retry" ? pending : undefined;
        if (action.kind === "edit" || (intent?.origin === "edit" && action.kind === "retry")) {
            if (!edit.current.dirty) { setInvalid(false); setPending(undefined); return; }
            if (edit.current.value.length === 0) {
                setPending(undefined);
                setInvalid(true);
                return;
            }
            intent = { path: edit.current.value, previousPath: edit.current.previousPath, origin: "edit" };
        }
        guard.current = true;
        const request = generation.current;
        let restoreDraftFocus = false;
        setBusy(true);
        try {
            if (action.kind === "auto" || action.kind === "select") {
                const path = action.kind === "auto" ? null : await client.selectUnityHub(edit.current.value || acceptedRef.current.unityHub.path);
                if (request !== generation.current) return;
                if (path === undefined) { restoreDraftFocus = edit.current.dirty; return; }
                intent = { path, previousPath: acceptedRef.current.settings.unity.hubPath, origin: action.kind };
            }
            if (intent === undefined) return;
            setPending(intent);
            const result = await settingsWriter.saveUnityHub(intent.path,
                action.kind === "retry" || intent.origin === "edit" ? { previousPath: intent.previousPath } : undefined);
            if (request !== generation.current) return;
            setPending(undefined);
            failedEdit.current = undefined;
            resetDraft(result);
            setInvalid(false);
            if (manageUnity && (intent.path !== null || intent.previousPath !== null)) {
                try {
                    await refreshInstallations("unityInstallationsRefresh");
                    if (request === generation.current) onInstallationsChanged?.();
                } catch {}
            }
        } catch (cause) {
            if (request !== generation.current) return;
            if (intent?.origin === "edit") failedEdit.current = intent.path ?? undefined;
            if (cause instanceof UnityHubConflictError) {
                resetDraft(acceptedRef.current);
                setPending(undefined);
                setInvalid(false);
            } else if (intent !== undefined) {
                setInvalid(true);
            }
        } finally {
            if (request === generation.current) {
                guard.current = false;
                setBusy(false);
                if (restoreDraftFocus) requestAnimationFrame(() => {
                    if (request === generation.current) group.current?.querySelector<HTMLElement>("#settings-unity-hub-path")?.focus();
                });
            }
        }
    };
    const location = accepted.unityHub;
    const pathLabel = location.status === "available" ? t("Detected by the system")
        : location.status === "unavailable" ? t("Unity Hub location is unavailable.") : t("Unity Hub was not found.");
    const download = accepted.settings.unity.hubPath === null && location.status === "not_found";
    const usable = location.status === "available" && location.targetToken !== null;
    const openLabel = download ? t("Download Unity Hub") : t("Open Unity Hub");
    const openDisabledReason = !canOpenHub || (download && !canDownload) ? t("Opening Unity Hub is unavailable on this connection.")
        : !usable && !download ? t("Choose a usable Unity Hub path or use Auto detect before opening it.")
            : edit.current.dirty ? t("Finish or cancel the path edit before continuing.")
                : pending !== undefined || state.failed ? t("Resolve the settings save error before continuing.")
                    : busy || state.saving ? t("Another settings action is in progress.") : undefined;
    const openHub = async () => {
        if (!active.current || guard.current || !canOpenHub || (!usable && !(download && canDownload)) || edit.current.dirty || pending !== undefined || state.saving || state.failed) return;
        guard.current = true;
        const request = generation.current;
        setBusy(true);
        try {
            const current = acceptedRef.current;
            const result = await client.unityHubOpen(current.revision, current.unityHub.targetToken);
            if (request !== generation.current) return;
            if (result.outcome === "download_required") await client.openUnityHubDownload();
        } catch (cause) {
            if (request !== generation.current) return;
            const { code } = normalizeRequestError(cause);
            if (["revision_conflict", "hub_path_changed", "hub_path_invalid", "hub_unavailable"].includes(code)) {
                await settingsWriter.reload().catch(() => {});
            }
        } finally {
            if (request === generation.current) { guard.current = false; setBusy(false); }
        }
    };
    return (
        <SettingsSection title={t("Unity Hub Path")} sectionRef={group}
            actions={<div className="action-row">
                <Button disabled={state.failed} softDisabled={busy || state.saving} onClick={() => void run({ kind: invalid && pending?.origin === "auto" ? "retry" : "auto" })} type="button" variant="tonal">{t(invalid && pending?.origin === "auto" ? "Retry" : "Auto detect")}</Button>
                <Button disabled={!canOpenHub || (!usable && !(download && canDownload))} softDisabled={busy || state.saving || state.failed || edit.current.dirty || pending !== undefined}
                    aria-describedby={openDisabledReason === undefined ? undefined : "settings-unity-hub-open-reason"} title={openDisabledReason}
                    widthLabels={[t("Open Unity Hub"), t("Download Unity Hub")]} onClick={() => void openHub()} type="button">{openLabel}</Button>
            </div>}
            onBlur={(event) => {
                if (resetting?.current || isSettingsResetTrigger(event.relatedTarget)) return;
                let target: EventTarget | null = event.relatedTarget;
                while (target instanceof Node) {
                    if (event.currentTarget.contains(target)) return;
                    const root = target.getRootNode();
                    target = root instanceof ShadowRoot ? root.host : null;
                }
                void run({ kind: "edit", trigger: "blur" });
            }}>
            <div className="settings-path-row">
                <PathField id="settings-unity-hub-path" label={t("Unity Hub Path")} error={invalid || (!edit.current.dirty && location.configuredPathStatus === "invalid")} readOnly={busy || state.failed}
                    placeholder={location.path === null && accepted.settings.unity.hubPath === null ? pathLabel : undefined} value={draft}
                    onFocus={() => { if (!edit.current.dirty) resetDraft(acceptedRef.current); }}
                    onInput={(value) => {
                        const current = acceptedRef.current;
                        if (value === edit.current.display || value === (current.unityHub.path ?? current.settings.unity.hubPath ?? "")) {
                            resetDraft(current);
                            if (pending?.origin === "edit") {
                                failedEdit.current = undefined;
                                setInvalid(false); setPending(undefined);
                            }
                            return;
                        }
                        failedEdit.current = undefined;
                        setInvalid(false);
                        setPending(undefined);
                        edit.current.value = value;
                        edit.current.dirty = value !== edit.current.display;
                        setDraft(value);
                    }}
                    onKeyDown={(event) => {
                        if (event.key === "Escape") {
                            event.preventDefault(); event.stopPropagation();
                            resetDraft(acceptedRef.current); failedEdit.current = undefined; setInvalid(false); setPending(undefined);
                        } else if (event.key === "Enter" && !event.nativeEvent.isComposing && event.keyCode !== 229) {
                            event.preventDefault();
                            void run({ kind: "edit", trigger: "enter" });
                        }
                    }} />
                <Button disabled={state.failed} softDisabled={busy || state.saving} onClick={() => void run({ kind: invalid && pending !== undefined && pending.origin !== "auto" ? "retry" : "select" })} type="button">{t(invalid && pending !== undefined && pending.origin !== "auto" ? "Retry" : "Select")}</Button>
            </div>
            {openDisabledReason === undefined ? null : <span className="visually-hidden" id="settings-unity-hub-open-reason">{openDisabledReason}</span>}
        </SettingsSection>
    );
}

function UnitySettingsSection({ client, initialRead, externalGeneration }: { client: GuiRpcClient; externalGeneration: number; initialRead: Promise<PageReadResult<SettingsAssociationsRead>> }) {
    const { t } = useTranslation();
    const available = useCapability(capabilities.unityRead);
    const manage = useCapability(capabilities.unityManage);
    const initial = use(initialRead);
    const initialUnity = initial.kind === "ready" ? use(initial.value.unity) : { status: "rejected", reason: initial.error } as const;
    const [loaded, setLoaded] = useState(initialUnity.status === "fulfilled");
    const [items, setItems] = useState<UnityInstallation[]>(initialUnity.status === "fulfilled" ? initialUnity.value?.installations ?? [] : []);
    const [cursor, setCursor] = useState<string | undefined>(initialUnity.status === "fulfilled" ? initialUnity.value?.nextCursor : undefined);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<RpcError | undefined>(initialUnity.status === "rejected" ? normalizeRequestError(initialUnity.reason) : undefined);
    const [mutation, setMutation] = useState<"refresh" | "select" | "register" | "remove">();
    const taskEvents = useCoreEvents();
    const [discovery, setDiscovery] = useState<string>();
    const [actionError, setActionError] = useState<RpcError>();
    const [removing, setRemoving] = useState<UnityInstallation>();
    const [detail,setDetail] = useState<UnityInstallation>();
    const detailRequest = useRef(0);
    async function openDetail(id:string) {
        const request = ++detailRequest.current;
        try {
            const result = await client.unityInstallationGet(id);
            if (isCurrent() && request === detailRequest.current) setDetail(result.installation);
        } catch (error) { if (isCurrent() && request === detailRequest.current) setActionError(normalizeRequestError(error)); }
    }
    const writeRequest = useGuiWrite(client, removing);
    useEffect(() => taskEvents?.subscribeAcceptedTasks(task => {
        if (task.batch?.method === "unity.installations.refresh" && writeRequest.owns("unityInstallationsRefresh", task.batch.key)) {
            setDiscovery(task.operationId);
        }
    }), [taskEvents, writeRequest]);
    const actionPending = useRef(false);
    const selectedPath = useRef("");
    const sectionRef = useRef<HTMLElement>(null);
    const isCurrent = useActionScope(client);
    const requestRef = useRef(0);
    const busyRef = useRef(false);
    const readAgain = useRef(false);
    const readFailure = useRef<unknown>(undefined);
    const initialGeneration = useRef(externalGeneration).current;

    const read = useCallback(async (next?: string) => {
        if (busyRef.current) { readAgain.current = true; return; }
        const request = ++requestRef.current;
        busyRef.current = true;
        setBusy(true);
        setError(undefined);
        readFailure.current = undefined;
        try {
            const page = await client.unityInstallationsList(next);
            if (request !== requestRef.current) return;
            setLoaded(true);
            setItems((current) => next === undefined ? page.installations : [...current, ...page.installations]);
            setCursor(page.nextCursor);
        } catch (caught: unknown) {
            readFailure.current = caught;
            if (request === requestRef.current) setError(normalizeRequestError(caught));
        } finally {
            if (request === requestRef.current) { busyRef.current = false; setBusy(false);
                if (readAgain.current) { readAgain.current = false; void read(); }
            }
        }
    }, [client]);

    const retryRead = useCoreInvalidation("settings:unity", ["unity"], async () => { await read(); if (readFailure.current !== undefined) throw readFailure.current; });

    useEffect(() => {
        if (available && externalGeneration !== initialGeneration) void read();
        return () => { requestRef.current += 1; busyRef.current = false; };
    }, [available, read, externalGeneration, initialGeneration]);

    const mutate = async (action: "refresh" | "select" | "remove") => {
        if (!manage || actionPending.current || (action === "remove" && removing === undefined)) return;
        actionPending.current = true;
        setMutation(action);
        setDiscovery(undefined);
        setActionError(undefined);
        try {
            if (action === "select") {
                const path = await client.selectFile("unityEditor", selectedPath.current || items[0]?.executablePath || "");
                if (!isCurrent() || path === undefined) return;
                selectedPath.current = path;
                setMutation("register");
                await writeRequest("unityInstallationRegister", path);
            } else if (action === "refresh") {
                await writeRequest("unityInstallationsRefresh");
            } else {
                await writeRequest("unityInstallationRemove", removing!.installationId, removing!.revision);
            }
            if (!isCurrent()) return;
            if (action === "remove") setRemoving(undefined);
            await read();
            if (!isCurrent()) return;
            if (readFailure.current !== undefined) setActionError(normalizeRequestError(readFailure.current));
            if (action === "remove") requestAnimationFrame(() => { if (isCurrent()) sectionRef.current?.querySelector("h2")?.focus(); });
        } catch (caught: unknown) {
            if (isCurrent()) setActionError(normalizeRequestError(caught));
        } finally {
            actionPending.current = false;
            if (isCurrent()) setMutation(undefined);
        }
    };
    const errorTitle = actionError?.code === "unity_version_unverified" ? t("Unity Editor version could not be verified.")
        : actionError?.code === "unity_installation_invalid" ? t("Unity installation could not be validated.") : undefined;
    const feedback = <MutationFeedback client={client} errorTitle={errorTitle} feedback={{ busy: mutation !== undefined, error: actionError }} />;
    const manageTitle = capabilityUnavailableTitle(manage, capabilities.unityManage, t);
    const controlsBusy = mutation !== undefined || busy;

    return (
        <SettingsSection className="settings-unity-installations" sectionRef={sectionRef} title={t("Unity installations")} actions={
            <div className="action-row">
                <LoadingButton disabled={!manage || controlsBusy} title={manageTitle} onClick={() => mutate("refresh")} type="button">{t("Discover and refresh")}</LoadingButton>
                <Button disabled={!manage || controlsBusy} title={manageTitle} onClick={() => void mutate("select")} type="button" variant="tonal">{t("Manually select")}</Button>
            </div>
        }>
            {mutation === undefined || mutation === "remove" ? null : <div className="action-row" role="status">{mutation === "refresh" && discovery
                ? <OperationFollow client={client} operationId={discovery}>{operation => <Progress label={t("Unity installations")} max={100} value={operation?.progress?.overallPercent} />}</OperationFollow>
                : <BusyIndicator label={t("Unity installations")} />}<span>{t(mutation === "refresh" ? "Searching for Unity installations…" : mutation === "select" ? "Selecting Unity Editor…" : "Registering Unity installation…")}</span></div>}
            {removing === undefined ? feedback : null}
            {!available ? <p className="field-hint">{t("Unity installations are unavailable on this connection.")}</p> : (
                <>
                    {error === undefined || loaded ? null : <div role="alert"><strong>{t("Unity installations could not be loaded.")}</strong><p>{t(requestErrorMessage((error).code))}</p><code>{(error).code}</code>{error.diagnosticId === undefined ? null : <p><code>{error.diagnosticId}</code></p>}
                        <Button disabled={busy} onClick={retryRead} type="button" variant="text">{t("Retry")}</Button>
                    </div>}
                    <DesktopList columns={[{ key: "version", header: t("Version"), width: "20%" }, { key: "path", header: t("Path"), className: "settings-path" }, { key: "source", header: t("Source"), width: 160 }, { key: "actions", header: t("Actions"), width: 96 }]} label={t("Unity installations")} minWidth={600} rows={items.map((item) => ({ key: item.installationId, cells: [<Button variant="text" type="button" onClick={() => void openDetail(item.installationId)}>{item.unityVersion}</Button>, <span title={displayPath(item.executablePath)}>{displayPath(item.executablePath)}</span>, t(unityInstallationSourceLabel(item.sourceKind)), <Button className="material-button--danger" disabled={!manage || controlsBusy} title={manageTitle} onClick={() => { setActionError(undefined); setRemoving(item); }} type="button" variant="text">{t("Remove")}</Button>] }))} />
                    {items.length === 0 ? loaded ? <p role="status">{t("No Unity installations registered")}</p> : busy ? <LoadingState title={t("Loading Unity installations…")} /> : null : null}
                    {cursor === undefined ? null : <Button disabled={busy} onClick={() => void read(cursor)} type="button" variant="text">{t("Load more installations")}</Button>}
                </>
            )}
            {detail && <Dialog open title={detail.unityVersion} onClose={() => setDetail(undefined)} actions={<DialogCloseButton>{t("Close")}</DialogCloseButton>}>
                <p title={displayPath(detail.executablePath)}>{displayPath(detail.executablePath)}</p>
                <p>{detail.architecture} · {t(unityInstallationSourceLabel(detail.sourceKind))}</p>
                <code>{detail.installationId}</code>
            </Dialog>}
            {removing === undefined ? null : <Dialog open dismissible={mutation === undefined} title={t("Remove Unity installation")} onClose={() => { setRemoving(undefined); setActionError(undefined); }} actions={<>
                <DialogCloseButton disabled={mutation !== undefined} variant="text">{t("Cancel")}</DialogCloseButton>
                <Button className="material-button--danger" disabled={!manage || mutation !== undefined} onClick={() => void mutate("remove")} type="button">{t("Remove installation")}</Button>
            </>}>
                <p>{t("Remove {name} from the list?", { name: `Unity ${removing.unityVersion}` })}</p>
                <p className="settings-path" title={displayPath(removing.executablePath)}>{displayPath(removing.executablePath)}</p>
                <p>{t("Only the ALCOMD registry entry is removed. The editor remains installed.")}</p>
                {feedback}
                {mutation === "remove" ? <BusyIndicator label={t("Remove installation")} /> : null}
            </Dialog>}
        </SettingsSection>
    );
}

export function SettingsEditor({ category, settingsWriter, snapshot, onApplied, onboarding = false }: Pick<SettingsWorkspaceProps, "category" | "settingsWriter" | "onApplied"> & { snapshot: SettingsGetResult; onboarding?: boolean }) {
    const { t } = useTranslation();
    const saving = useSyncExternalStore(settingsWriter.subscribe, settingsWriter.getSnapshot);
    const baseline = saving.accepted ?? snapshot;
    const settings = saving.settings ?? snapshot.settings;
    useEffect(() => {
        settingsWriter.seed(snapshot);
        onApplied(snapshot);
    }, [settingsWriter, snapshot, onApplied]);


    const appearanceAtDefaults = settings.locale === "system" && (onboarding || settings.appearance.motion === "system");
    return (
        <div className="settings-editor" hidden={category !== "appearance"}>
            <SettingsSection title={t("Appearance")} hidden={category !== "appearance"} actions={<SettingsResetButton title={t("Appearance")} disabled={saving.saving || saving.failed || appearanceAtDefaults} onRestore={() => settingsWriter.restoreDefaults(
                onboarding ? { locale: "system" } : { locale: "system", appearance: { motion: "system" } },
                onboarding ? { locale: baseline.settings.locale } : { locale: baseline.settings.locale, appearance: { motion: baseline.settings.appearance.motion } })} />}>
                <div className="settings-row">
                    <label htmlFor="settings-locale">{t("Language")}</label>
                    <Select id="settings-locale" label={t("Language")} onChange={(value) => settingsWriter.change({ locale: value as SettingsLocale })}
                        options={[{ label: t("System"), value: "system" }, { label: "English", value: "en-US" }, { label: "简体中文", value: "zh-CN" }, { label: "日本語", value: "ja-JP" }]} value={settings.locale} />
                </div>
                {!onboarding && <div className="settings-row">
                    <label htmlFor="settings-motion">{t("GUI animation")}</label>
                    <Select id="settings-motion" label={t("GUI animation")} value={settings.appearance.motion}
                        onChange={(value) => settingsWriter.change({ appearance: { motion: value as OfficialSettings["appearance"]["motion"] } })}
                        options={[{ label: t("System"), value: "system" }, { label: t("Enable animations"), value: "full" }, { label: t("Disable animations"), value: "reduced" }]} />
                </div>}
            </SettingsSection>
            {!onboarding && <SettingsSection title={t("Window")} hidden={category !== "appearance"} actions={<SettingsResetButton title={t("Window")} disabled={saving.saving || saving.failed || (!settings.window.rememberState && !settings.window.fullscreen && !settings.window.runInBackground)} onRestore={() => settingsWriter.restoreDefaults(
                { window: { rememberState: false, fullscreen: false, runInBackground: false } }, { window: { ...baseline.settings.window } })} />}>
                <Checkbox checked={settings.window.runInBackground} label={t("Keep Core running after all clients close")}
                    onChange={(runInBackground) => settingsWriter.change({ window: { runInBackground } })} />
                <Checkbox checked={settings.window.fullscreen} label={t("Full screen mode (F11)")}
                    onChange={(fullscreen) => settingsWriter.change({ window: { fullscreen } })} />
                <Checkbox checked={settings.window.rememberState} label={t("Remember window size and maximized state")}
                    onChange={(rememberState) => settingsWriter.change({ window: { rememberState } })} />
            </SettingsSection>}
            <SettingsSection title={t("Theme")} hidden={category !== "appearance"} actions={<SettingsResetButton title={t("Theme")} disabled={saving.saving || saving.failed || (settings.appearance.mode === "system" && settings.appearance.sourceColor === null && settings.appearance.scheme === "vibrant")} onRestore={() => settingsWriter.restoreDefaults({ appearance: { mode: "system", sourceColor: null, scheme: "vibrant" } }, { appearance: themePreferences(baseline) })} />}>
                <ThemeControls value={settings.appearance} onChange={(appearance) => settingsWriter.change({ appearance })} />
            </SettingsSection>
        </div>
    );
}
