import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { productFamily } from "@alcomd/ui";
import { arrowBackIcon, taskCenterIcon } from "@alcomd/ui/icons";
import { useTranslation } from "./i18n";
import { Button, Icon, IconButton, Progress, RadioGroup } from "./Material";
import {
    onboardingSteps, unfinishedOnboardingStep, type OnboardingProgress, type OnboardingPurpose,
    type OnboardingStep, type OnboardingStore
} from "./onboarding-progress";
import { setupVrchatResources } from "./onboarding-vrchat-resources";
import { capabilities, useCapability } from "./capabilities";
import { useCoreEvents } from "./core-events-ui";
import { useGuiWrite } from "./gui-write-attempt";
import { normalizeRequestError, requestErrorMessage } from "./request-errors";
import { PageHeader } from "./PageHeader";
import type { SettingsGetResult } from "./core-models";
import type { GuiRpcClient } from "./rpc";
import { ScrollArea, useScrollArea } from "./ScrollArea";
import { SelectiveImportSection } from "./SelectiveImportSection";
import type { SettingsAutosave } from "./settings-autosave";
import { SettingsResetBoundary } from "./SettingsResetButton";
import { SettingsEditor, StorageDirectoryRow, UnityHubSettingsSection } from "./SettingsWorkspace";
import "./Onboarding.css";

const titles = {
    appearance: "Welcome to {product}",
    purpose: "What will you use {product} for?",
    import: "Import existing data",
    unityHub: "Unity Hub",
    directories: "Project and backup folders",
    finish: "Get started with {product}"
} satisfies Record<OnboardingStep, string>;

const progressLabels = { ...titles, appearance: "Appearance", purpose: "Project purpose" };

const extensionSetupMessages: Record<string, string> = {
    onboarding_extension_review_required: "VRChat Resources needs to be reviewed in Extensions.",
    onboarding_extension_interrupted: "The extension installation was interrupted.",
    onboarding_install_pending: "The installation is still running. Try again to check its progress.",
    onboarding_save_failed: "Could not save setup progress. Try again."
};

export type SaveOnboarding = (update: (previous: OnboardingProgress) => OnboardingProgress) => Promise<OnboardingProgress>;

interface OnboardingSettings {
    client: GuiRpcClient;
    settingsWriter: SettingsAutosave;
    onSettingsApplied(value: SettingsGetResult): void;
}

export function OnboardingGate({ children, store, onComplete, ...settings }: OnboardingSettings & {
    children(restart?: () => Promise<void>): ReactNode;
    store: OnboardingStore | undefined;
    onComplete(): void;
}) {
    const { t } = useTranslation();
    const [progress, setProgress] = useState<OnboardingProgress>();
    const [failed, setFailed] = useState(false);
    const [retry, setRetry] = useState(0);
    const [bypassed, setBypassed] = useState(false);
    const current = useRef<OnboardingProgress | undefined>(undefined);
    const writes = useRef(Promise.resolve());
    const scrollRef = useScrollArea<HTMLElement>();
    useEffect(() => {
        if (store === undefined) return;
        let active = true;
        void store.read().then((value) => {
            if (!active) return;
            current.current = value;
            setProgress(value);
        }).catch(() => { if (active) setFailed(true); });
        return () => { active = false; };
    }, [store, retry]);
    function enqueue<T>(write: () => Promise<T>): Promise<T> {
        const task = writes.current.then(write);
        writes.current = task.then(() => undefined, () => undefined);
        return task;
    }
    const save: SaveOnboarding = (update) => enqueue(async () => {
        if (store === undefined || current.current === undefined) throw new Error("Onboarding is unavailable");
        const previous = current.current;
        const next = update(previous);
        if (next === previous) return previous;
        await store.save(next);
        current.current = next;
        if (unfinishedOnboardingStep(previous) !== undefined && unfinishedOnboardingStep(next) === undefined) onComplete();
        setProgress(next);
        return next;
    });
    const restart = store === undefined ? undefined : () => enqueue(async () => {
        const next = await store.reset();
        current.current = next;
        setProgress(next);
        setFailed(false);
        setBypassed(false);
    });

    if (store === undefined || bypassed) return children(restart);
    const step = progress === undefined ? undefined : unfinishedOnboardingStep(progress);
    if (progress !== undefined && step === undefined) return children(restart);
    return <div className="onboarding-host">
        {progress !== undefined && step !== undefined
            ? <Onboarding {...settings} initialStep={step} progress={progress} save={save} />
            : <div className="app-body onboarding-workspace">
                <div aria-hidden="true" />
                <main id="main-content" className="main-content onboarding-loading" ref={scrollRef}>
                    {failed ? <><p role="alert">{t("Could not read setup progress.")}</p>
                        <div className="onboarding-actions">
                            <Button variant="text" onClick={() => setBypassed(true)}>{t("Open projects for this session")}</Button>
                            <Button onClick={() => { setFailed(false); setRetry((value) => value + 1); }}>{t("Retry")}</Button>
                        </div></> : <Progress label={t("Loading")} />}
                </main>
            </div>}
    </div>;
}

function Onboarding({ client, initialStep, onSettingsApplied, progress, save, settingsWriter }: OnboardingSettings & {
    initialStep: OnboardingStep;
    progress: OnboardingProgress;
    save: SaveOnboarding;
}) {
    const { t } = useTranslation();
    const [step, setStep] = useState(initialStep);
    const [purpose, setPurpose] = useState(progress.purpose);
    const [saving, setSaving] = useState(false);
    const [saveFailed, setSaveFailed] = useState(false);
    const [actionBusy, setActionBusy] = useState(false);
    const [importReviewed, setImportReviewed] = useState(false);
    const [installing, setInstalling] = useState(false);
    const [installError, setInstallError] = useState<string>();
    const [installOperation, setInstallOperation] = useState<string>();
    const [installPercent, setInstallPercent] = useState<number>();
    const installAttempt = useRef<AbortController | undefined>(undefined);
    const events = useCoreEvents();
    const canManageExtensions = useCapability(capabilities.extensionsLifecycle);
    const canInstallExtensions = useCapability(capabilities.extensionsRemoteInstall);
    // The purpose page owns the result presentation; Core still tracks any accepted task.
    const setupClient = events?.client ?? client;
    const write = useGuiWrite(setupClient);
    const [hubDirty, setHubDirty] = useState(false);
    const [projectDirty, setProjectDirty] = useState(false);
    const [backupDirty, setBackupDirty] = useState(false);
    const [projectBusy, setProjectBusy] = useState(false);
    const [backupBusy, setBackupBusy] = useState(false);
    const pending = useRef(false);
    const heading = useRef<HTMLHeadingElement>(null);
    const activeProgress = useRef<HTMLLIElement>(null);
    const settings = useSyncExternalStore(settingsWriter.subscribe, settingsWriter.getSnapshot);
    const snapshot = settings.accepted;
    const steps = onboardingSteps;
    const finalStep = step === "finish";
    const position = finalStep ? steps.length : steps.indexOf(step);
    const previousStep = steps[position - 1];
    const title = t(titles[step], { product: productFamily });
    const progressText = (step === "purpose" ? purpose : progress.purpose) === null
        ? t("Step {current}", { current: position + 1 })
        : t("Step {current} of {total}", { current: position + 1, total: steps.length });
    const settingsStep = step === "appearance" || step === "unityHub" || step === "directories";
    const dirty = (step === "unityHub" && hubDirty) || (step === "directories" && (projectDirty || backupDirty));
    const busy = saving || installing || actionBusy || (step === "directories" && (projectBusy || backupBusy)) || (settingsStep && settings.saving);
    const navigationBlocked = busy || dirty;
    const needsPurpose = progress.purpose === null && step !== "appearance" && step !== "purpose" && !finalStep;
    useEffect(() => {
        heading.current?.focus();
        activeProgress.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
    }, [step]);
    useEffect(() => {
        const original = document.title;
        document.title = finalStep ? `${title} · ${original}` : `${progressText} · ${title} · ${original}`;
        return () => { document.title = original; };
    }, [finalStep, progressText, title]);
    useEffect(() => () => installAttempt.current?.abort(), [client]);

    const canNavigate = () => !navigationBlocked && !pending.current && !(settingsStep && settingsWriter.getSnapshot().saving);

    async function saveAndNavigate(update: Parameters<SaveOnboarding>[0], destination?: OnboardingStep) {
        pending.current = true;
        setSaving(true);
        setSaveFailed(false);
        try {
            await save(update);
            if (destination !== undefined) setStep(destination);
        } catch {
            setSaveFailed(true);
        } finally {
            pending.current = false;
            setSaving(false);
        }
    }

    function jumpTo(destination: OnboardingStep) {
        if (!canNavigate() || destination === step) return;
        if (step === "purpose" && destination !== "appearance" && destination !== "finish" && purpose !== null && purpose !== progress.purpose) {
            void saveAndNavigate((previous) => ({ ...previous, purpose }), destination);
            return;
        }
        setSaveFailed(false);
        setStep(destination);
    }

    function finishVrchatChoice(previous: OnboardingProgress): OnboardingProgress {
        return { ...previous, purpose: "vrchat", completed: [...new Set([...previous.completed, "vrchatResources" as const])] };
    }

    async function installVrchatResources() {
        const attempt = new AbortController();
        installAttempt.current = attempt;
        pending.current = true;
        setInstallPercent(undefined);
        setInstalling(true);
        setInstallError(undefined);
        setSaveFailed(false);
        const persist = async (update: Parameters<SaveOnboarding>[0]) => {
            attempt.signal.throwIfAborted();
            return save(update).catch(() => { throw { code: "onboarding_save_failed" }; });
        };
        try {
            const accepted = await persist((previous) => previous.purpose === "vrchat" ? previous : { ...previous, purpose: "vrchat" });
            if (!canManageExtensions) throw { code: "capability_required" };
            if (accepted.pendingInstall?.operationId) setInstallOperation(accepted.pendingInstall.operationId);
            await setupVrchatResources({
                client: setupClient, events, canInstall: canInstallExtensions, signal: attempt.signal, pendingInstall: accepted.pendingInstall,
                onProgress: setInstallPercent,
                savePending: async (value) => {
                    if (value?.operationId) setInstallOperation(value.operationId);
                    await persist((previous) => ({ ...previous, pendingInstall: value }));
                },
                enable: (extension) => write("extensionEnable", extension.extensionId, extension.revision, { onboarding: true }),
            });
            await persist((previous) => finishVrchatChoice({ ...previous, pendingInstall: null }));
            if (!attempt.signal.aborted) setStep("import");
        } catch (caught) {
            if (!attempt.signal.aborted) setInstallError(normalizeRequestError(caught).code);
        } finally {
            if (installAttempt.current === attempt) {
                installAttempt.current = undefined;
                pending.current = false;
                setInstalling(false);
            }
        }
    }

    function next() {
        if (!canNavigate() || (step === "purpose" && purpose === null)) return;
        if (step === "purpose" && purpose === "vrchat") {
            void installVrchatResources();
            return;
        }
        if (needsPurpose) {
            jumpTo("purpose");
            return;
        }
        void saveAndNavigate((previous) => {
            if (step === "purpose") return previous.purpose === purpose ? previous : { ...previous, purpose };
            return previous.completed.includes(step) ? previous : { ...previous, completed: [...previous.completed, step] };
        }, finalStep ? undefined : (steps[position + 1] ?? "finish"));
    }

    const retrySettings = () => { void settingsWriter.reload().catch(() => {}); };
    return <div className="app-body onboarding-workspace">
        <aside className="primary-navigation onboarding-sidebar">
            <ScrollArea className="onboarding-step-scroll">
                <ol className="navigation-list onboarding-steps" role="list" aria-label={t("Setup progress")}>
                    {steps.map((item, index) => {
                        const current = step === item;
                        const completed = !current && (item === "purpose" ? progress.purpose !== null : progress.completed.includes(item));
                        const label = t(progressLabels[item]);
                        const accessibleLabel = completed ? `${label} — ${t("Completed")}` : label;
                        const activate = () => jumpTo(item);
                        const marker = <span className="onboarding-step-marker" aria-hidden="true">
                            {completed ? <Icon asset={taskCenterIcon} /> : index + 1}
                        </span>;
                        return <li key={item} ref={current ? activeProgress : undefined} aria-current={current ? "step" : undefined} data-completed={completed} title={label}>
                            <Button type="button" variant="text" className="onboarding-step-button" aria-label={accessibleLabel}
                                disabled={navigationBlocked} onClick={activate}>
                                <span className="onboarding-step-content">{marker}<span className="onboarding-step-label">{label}</span></span>
                            </Button>
                            <IconButton type="button" className="onboarding-step-icon-button" label={accessibleLabel}
                                disabled={navigationBlocked} onClick={activate}>{marker}</IconButton>
                        </li>;
                    })}
                </ol>
            </ScrollArea>
            <div className="navigation-list onboarding-sidebar-footer" aria-current={finalStep ? "step" : undefined}>
                <Button type="button" variant="text" className="onboarding-step-button onboarding-sidebar-finish-button"
                    disabled={navigationBlocked} onClick={() => jumpTo("finish")}>
                    <span className="onboarding-step-content">
                        <span className="onboarding-step-marker onboarding-sidebar-finish-marker" aria-hidden="true"><Icon asset={arrowBackIcon} /></span>
                        <span className="onboarding-step-label">{t(finalStep ? "Get started" : "Skip setup")}</span>
                    </span>
                </Button>
            </div>
        </aside>
        <main id="main-content" className="main-content onboarding-page" aria-labelledby="onboarding-heading" data-notification-task={installOperation}>
            <PageHeader title={title} titleId="onboarding-heading" titleRef={heading} />
            <ScrollArea key={step} className="onboarding-body" role="group" aria-labelledby="onboarding-heading" tabIndex={0}>
                <SettingsResetBoundary>
                    <div className={finalStep ? "onboarding-content onboarding-finish" : "onboarding-content"}>
                        {needsPurpose && <p>{t("Choose a project purpose before continuing.")}</p>}
                        {settingsStep && snapshot === undefined && <div role="status">
                            <p>{t("Settings are not available yet. You can continue with the defaults.")}</p>
                            <Button variant="text" onClick={retrySettings}>{t("Retry")}</Button>
                        </div>}
                        {step === "appearance" && snapshot && <SettingsEditor category="appearance" onboarding
                            settingsWriter={settingsWriter} snapshot={snapshot} onApplied={onSettingsApplied} />}
                        {step === "purpose" && <div className="onboarding-purpose">
                            <RadioGroup id="onboarding-purpose" label={t("Project purpose")} value={purpose ?? ""} disabled={busy}
                                onChange={(value) => { if (value === "general" || value === "vrchat") { setPurpose(value); setInstallError(undefined); } }}
                                options={[
                                    { value: "general", label: t("General projects"), description: t("Manage projects and add extensions as you need them.") },
                                    { value: "vrchat", label: t("VRChat projects"), description: t("Install and enable VRChat Resources for VRChat repositories and project templates.") }
                                ]} />
                            {installing && <div role="status"><p>{t("Setting up VRChat Resources…")}</p>
                                <Progress label={t("Setting up VRChat Resources…")} max={100} value={installPercent} /></div>}
                            {installError && <div>
                                <p role="alert" data-notification-error={installError}>{t(extensionSetupMessages[installError] ?? requestErrorMessage(installError))}</p>
                                <Button variant="text" disabled={busy} onClick={() => {
                                    if (canNavigate()) void saveAndNavigate(finishVrchatChoice, "import");
                                }}>{t("Continue without VRChat Resources")}</Button>
                            </div>}
                        </div>}
                        {step === "import" && <SelectiveImportSection client={client} onboarding
                            onSettingsApplied={onSettingsApplied} onBusyChange={setActionBusy} onReviewChange={setImportReviewed} />}
                        {step === "unityHub" && snapshot && <UnityHubSettingsSection client={client} snapshot={snapshot} settingsWriter={settingsWriter}
                            onBusyChange={setActionBusy} onDirtyChange={setHubDirty} />}
                        {step === "directories" && snapshot && <>
                            <p>{t("Keep the default folders or choose where new projects and backups are saved.")}</p>
                            <StorageDirectoryRow client={client} snapshot={snapshot} settingsWriter={settingsWriter}
                                directoryKey="projectDirectory" label={t("Default project location")} onBusyChange={setProjectBusy} onDirtyChange={setProjectDirty} />
                            <StorageDirectoryRow client={client} snapshot={snapshot} settingsWriter={settingsWriter}
                                directoryKey="backupDirectory" label={t("Default backup location")} onBusyChange={setBackupBusy} onDirtyChange={setBackupDirty} />
                        </>}
                        {finalStep && <>
                            <div className="onboarding-finish-art" aria-hidden="true">
                                <span className="onboarding-finish-emblem"><Icon asset={taskCenterIcon} /></span>
                            </div>
                            <p>{t("Select Finish to open Projects.")}</p>
                        </>}
                        {dirty && <p role="status">{t("Press Enter to save the folder or path, or Escape to discard the edit.")}</p>}
                        {settingsStep && settings.failed && <Button variant="text" onClick={() => void settingsWriter.retry()}>{t("Retry saving settings")}</Button>}
                    </div>
                </SettingsResetBoundary>
            </ScrollArea>
            <footer className="onboarding-footer">
                {saveFailed && <p role="alert">{t("Could not save setup progress. Try again.")}</p>}
                <div className="onboarding-actions">
                    <div className="onboarding-forward">
                        <Button type="button" variant="outlined" disabled={navigationBlocked || previousStep === undefined}
                            onClick={() => { if (previousStep !== undefined) jumpTo(previousStep); }}>{t("Previous")}</Button>
                        <Button type="button" variant={importReviewed ? "text" : "filled"}
                            disabled={busy || dirty || (step === "purpose" && purpose === null)} onClick={next}>
                            {t(finalStep ? "Finish" : importReviewed ? "Skip import" : "Next")}
                        </Button>
                    </div>
                </div>
            </footer>
        </main>
    </div>;
}
