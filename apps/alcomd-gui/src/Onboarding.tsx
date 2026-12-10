import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { productFamily } from "@alcomd/ui";
import { useTranslation } from "./i18n";
import { Button, Progress, RadioGroup } from "./Material";
import {
    onboardingSteps, unfinishedOnboardingStep, type OnboardingProgress, type OnboardingPurpose,
    type OnboardingStep, type OnboardingStore
} from "./onboarding-progress";
import { OnboardingVrchatResources } from "./OnboardingVrchatResources";
import type { SettingsGetResult } from "./core-models";
import type { GuiRpcClient } from "./rpc";
import { SelectiveImportSection } from "./SelectiveImportSection";
import type { SettingsAutosave } from "./settings-autosave";
import { SettingsResetBoundary } from "./SettingsResetButton";
import { SettingsEditor, StorageDirectoryRow, UnityHubSettingsSection } from "./SettingsWorkspace";
import "./Onboarding.css";

const titles = {
    appearance: "Welcome to {product}",
    purpose: "What will you use {product} for?",
    vrchatResources: "VRChat Resources",
    import: "Import existing data",
    unityHub: "Unity Hub",
    directories: "Project and backup folders"
} satisfies Record<OnboardingStep, string>;

export type SaveOnboarding = (update: (previous: OnboardingProgress) => OnboardingProgress) => Promise<OnboardingProgress>;

interface OnboardingSettings {
    client: GuiRpcClient;
    settingsWriter: SettingsAutosave;
    onSettingsApplied(value: SettingsGetResult): void;
}

export function OnboardingGate({ children, store, onComplete, onExitPreview, ...settings }: OnboardingSettings & {
    children: ReactNode;
    store: OnboardingStore | undefined;
    onComplete(): void;
    onExitPreview?(): void;
}) {
    const { t } = useTranslation();
    const [progress, setProgress] = useState<OnboardingProgress>();
    const [failed, setFailed] = useState(false);
    const [retry, setRetry] = useState(0);
    const [bypassed, setBypassed] = useState(false);
    const current = useRef<OnboardingProgress | undefined>(undefined);
    const writes = useRef(Promise.resolve());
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
    const save: SaveOnboarding = (update) => {
        const task = writes.current.then(async () => {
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
        writes.current = task.then(() => undefined, () => undefined);
        return task;
    };

    if (store === undefined || bypassed) return children;
    if (progress === undefined) return <main id="main-content" className="onboarding">
        <section className="onboarding-page">
            {failed ? <><p role="alert">{t("Could not read setup progress.")}</p>
                <div className="onboarding-actions">
                    <Button variant="text" onClick={() => setBypassed(true)}>{t("Open projects for this session")}</Button>
                    <Button onClick={() => { setFailed(false); setRetry((value) => value + 1); }}>{t("Retry")}</Button>
                </div></> : <Progress label={t("Loading")} />}
        </section>
    </main>;
    const step = unfinishedOnboardingStep(progress);
    return step === undefined ? children : <Onboarding {...settings} initialStep={step} progress={progress} save={save} onExitPreview={onExitPreview} />;
}

function Onboarding({ client, initialStep, onExitPreview, onSettingsApplied, progress, save, settingsWriter }: OnboardingSettings & {
    initialStep: OnboardingStep;
    progress: OnboardingProgress;
    save: SaveOnboarding;
    onExitPreview?(): void;
}) {
    const { t } = useTranslation();
    const [step, setStep] = useState(initialStep);
    const [purpose, setPurpose] = useState(progress.purpose);
    const [saving, setSaving] = useState(false);
    const [saveFailed, setSaveFailed] = useState(false);
    const [actionBusy, setActionBusy] = useState(false);
    const [vrchatReady, setVrchatReady] = useState(false);
    const [hubDirty, setHubDirty] = useState(false);
    const [projectDirty, setProjectDirty] = useState(false);
    const [backupDirty, setBackupDirty] = useState(false);
    const [projectBusy, setProjectBusy] = useState(false);
    const [backupBusy, setBackupBusy] = useState(false);
    const pending = useRef(false);
    const heading = useRef<HTMLHeadingElement>(null);
    const settings = useSyncExternalStore(settingsWriter.subscribe, settingsWriter.getSnapshot);
    const snapshot = settings.accepted;
    const steps = onboardingSteps(step === "purpose" ? purpose : progress.purpose);
    const position = steps.indexOf(step);
    const title = t(titles[step], { product: productFamily });
    const progressText = (step === "purpose" ? purpose : progress.purpose) === null
        ? t("Step {current}", { current: position + 1 })
        : t("Step {current} of {total}", { current: position + 1, total: steps.length });
    const settingsStep = step === "appearance" || step === "unityHub" || step === "directories";
    const dirty = (step === "unityHub" && hubDirty) || (step === "directories" && (projectDirty || backupDirty));
    const busy = saving || actionBusy || (step === "directories" && (projectBusy || backupBusy)) || (settingsStep && settings.saving);
    useEffect(() => { heading.current?.focus(); }, [step]);
    useEffect(() => {
        const original = document.title;
        document.title = `${progressText} · ${title} · ${original}`;
        return () => { document.title = original; };
    }, [progressText, title]);

    async function next(skipRemaining = false) {
        if (busy || pending.current || dirty || (settingsStep && settingsWriter.getSnapshot().saving) || (step === "purpose" && purpose === null)) return;
        pending.current = true;
        setSaving(true);
        setSaveFailed(false);
        try {
            const nextProgress = await save((previous) => {
                if (skipRemaining) {
                    const completed = onboardingSteps(previous.purpose).filter((item) => item !== "purpose");
                    return { ...previous, completed };
                }
                if (step === "purpose") return { ...previous, purpose };
                return previous.completed.includes(step) ? previous : { ...previous, completed: [...previous.completed, step] };
            });
            const flow = onboardingSteps(nextProgress.purpose);
            const following = flow[flow.indexOf(step) + 1];
            if (following !== undefined && !skipRemaining) setStep(following);
        } catch {
            setSaveFailed(true);
        } finally {
            pending.current = false;
            setSaving(false);
        }
    }

    const retrySettings = () => { void settingsWriter.reload().catch(() => {}); };
    return <main id="main-content" className="onboarding">
        <section className="onboarding-page" aria-labelledby="onboarding-heading">
            <header>
                <p className="onboarding-progress">{progressText}</p>
                <h1 id="onboarding-heading" ref={heading} tabIndex={-1}>{title}</h1>
            </header>
            <SettingsResetBoundary>
                <div className="onboarding-content">
                    {step === "appearance" && <p>{t("Manage your projects, packages and templates in one place. Extensions add tools and resources for the projects you work on.")}</p>}
                    {settingsStep && snapshot === undefined && <div role="status">
                        <p>{t("Settings are not available yet. You can continue with the defaults.")}</p>
                        <Button variant="text" onClick={retrySettings}>{t("Retry")}</Button>
                    </div>}
                    {step === "appearance" && snapshot && <SettingsEditor category="appearance" showWindow={false}
                        settingsWriter={settingsWriter} snapshot={snapshot} onApplied={onSettingsApplied} />}
                    {step === "purpose" && <div className="onboarding-purpose">
                        <RadioGroup id="onboarding-purpose" label={t("Project purpose")} value={purpose ?? ""} disabled={saving}
                            onChange={(value) => { if (value === "general" || value === "vrchat") setPurpose(value); }}
                            options={[
                                { value: "general", label: t("General projects"), description: t("Manage projects and add extensions as you need them.") },
                                { value: "vrchat", label: t("VRChat projects"), description: t("Set up VRChat repositories and templates with VRChat Resources.") }
                            ]} />
                    </div>}
                    {step === "vrchatResources" && <OnboardingVrchatResources client={client} pendingInstall={progress.pendingInstall}
                        save={save} onBusyChange={setActionBusy} onReadyChange={setVrchatReady} />}
                    {step === "import" && <SelectiveImportSection onBusyChange={setActionBusy} />}
                    {step === "unityHub" && snapshot && <UnityHubSettingsSection client={client} snapshot={snapshot} settingsWriter={settingsWriter}
                        onBusyChange={setActionBusy} onDirtyChange={setHubDirty} />}
                    {step === "directories" && snapshot && <>
                        <p>{t("Keep the default folders or choose where new projects and backups are saved.")}</p>
                        <StorageDirectoryRow client={client} snapshot={snapshot} settingsWriter={settingsWriter}
                            directoryKey="projectDirectory" label={t("Default project location")} onBusyChange={setProjectBusy} onDirtyChange={setProjectDirty} />
                        <StorageDirectoryRow client={client} snapshot={snapshot} settingsWriter={settingsWriter}
                            directoryKey="backupDirectory" label={t("Default backup location")} onBusyChange={setBackupBusy} onDirtyChange={setBackupDirty} />
                    </>}
                    {dirty && <p role="status">{t("Press Enter to save the folder or path, or Escape to discard the edit.")}</p>}
                    {settingsStep && settings.failed && <Button variant="text" onClick={() => void settingsWriter.retry()}>{t("Retry saving settings")}</Button>}
                </div>
            </SettingsResetBoundary>
            {saveFailed && <p role="alert">{t("Could not save setup progress. Try again.")}</p>}
            <footer className="onboarding-actions">
                {onExitPreview && <Button variant="text" disabled={busy || dirty} onClick={onExitPreview}>{t("Exit setup preview")}</Button>}
                {position > 0 && <Button variant="text" disabled={busy || dirty} onClick={() => { setSaveFailed(false); setStep(steps[position - 1]!); }}>{t("Back")}</Button>}
                <div className="onboarding-forward">
                    {step === "vrchatResources" && <Button variant="text" disabled={busy} onClick={() => void next(true)}>{t("Enter projects")}</Button>}
                    <Button type="button" disabled={busy || dirty || (step === "purpose" && purpose === null)} onClick={() => void next()}>
                        {t(step === "directories" ? "Enter projects" : step === "vrchatResources" && !vrchatReady ? "Install later" : "Continue")}
                    </Button>
                </div>
            </footer>
        </section>
    </main>;
}
