import { useGuiWrite } from "./gui-write-attempt";
import { withActionNotification } from "./app-notifications";
import { requestErrorMessage } from "./request-errors";
import { useTranslation } from "./i18n";
import type { RpcError } from "@alcomd/sdk";
import { flipToFrontIcon, playArrowIcon, taskCenterIcon } from "@alcomd/ui/icons";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { DialogCloseButton, Button, ButtonProgress, Dialog, Icon, restoreDialogFocus, Select } from "./Material";
import { capabilities, capabilityUnavailableTitle, useCapability } from "./capabilities";
import type { ProjectSnapshot, UnityLaunchOptionsResult } from "./core-models";
import { normalizeRpcError, type GuiRpcClient } from "./rpc";
import { displayPath } from "./display-path";
import { useUnityWindowState } from "./unity-window-observation";

export interface ProjectUnityLaunchAction {
    disabled: boolean;
    icon: ReactNode;
    label: string;
    onClick(): void;
    title?: string;
    widthLabels?: readonly string[];
    "aria-busy"?: boolean;
}

export function useUnityWindowAction(client: GuiRpcClient, project: ProjectSnapshot, launch: () => void, launchDisabled: boolean, busy: boolean, title?: string) {
    const { t } = useTranslation();
    const canReadProject = useCapability(capabilities.projectsRead);
    const canReadUnity = useCapability(capabilities.unityRead);
    const canFocus = useCapability(capabilities.desktopActions);
    const native = canReadProject && canReadUnity && canFocus ? client.unityWindows : undefined;
    const { projectId, revision } = project;
    const state = useUnityWindowState(native, projectId, revision);
    const pending = useRef<object | undefined>(undefined);
    useEffect(() => () => { pending.current = undefined; }, [native, projectId, revision]);

    const focus = async () => {
        if (native === undefined || projectId === undefined || revision === undefined || pending.current !== undefined) return;
        const request = {};
        pending.current = request;
        try {
            await withActionNotification(client, "Bring to front", async () => {
                try {
                    await native.focus(projectId, revision);
                } catch (error) {
                    if (normalizeRpcError(error).code !== "unity_window_not_found") throw error;
                }
            }, false);
        } catch {
            // The notification controller already presented the activation failure.
        } finally {
            if (pending.current === request) pending.current = undefined;
        }
    };
    const open = t("Open Unity");
    const opening = t("Opening…");
    const alreadyOpen = t("Unity is open");
    const front = t("Bring to front");
    const windowIsActive = state === "opening" || state === "open" || state === "ready";
    const action: ProjectUnityLaunchAction = {
        disabled: busy || state === "opening" || state === "open" || (state !== "ready" && launchDisabled),
        icon: state === "opening" ? <ButtonProgress slot="icon" /> :
            <Icon asset={state === "ready" ? flipToFrontIcon : state === "open" ? taskCenterIcon : playArrowIcon} slot="icon" />,
        label: state === "opening" ? opening : state === "open" ? alreadyOpen : state === "ready" ? front : open,
        onClick: state === "ready" ? () => void focus() : launch,
        title: windowIsActive ? undefined : title,
        widthLabels: native === undefined ? undefined : [open, opening, alreadyOpen, front],
        "aria-busy": state === "opening" || undefined
    };
    return { action, windowIsActive };
}

export type ProjectUnitySelection = {
    kind: "missing" | "choose";
    options: UnityLaunchOptionsResult;
    trigger: HTMLElement | null;
};

export function useProjectUnityLaunch({ client, navigate, onLaunchSettled, onSelect, project }: {
    client: GuiRpcClient;
    navigate(path: string): void;
    onLaunchSettled?(): void;
    onSelect?(selection: ProjectUnitySelection): void;
    project: ProjectSnapshot;
}) {
    const { t } = useTranslation();
    const writeRequest = useGuiWrite(client, project.projectId);
    const canLaunch = useCapability(capabilities.unityLaunch);
    const [busy, setBusy] = useState(false);
    const [selection, setSelection] = useState<ProjectUnitySelection>();
    const pending = useRef(false);
    const generation = useRef(0);
    const { projectId, revision } = project;

    useEffect(() => {
        setBusy(false);
        setSelection(undefined);
        return () => { generation.current += 1; pending.current = false; };
    }, [client, projectId, revision]);

    const open = async () => {
        if (!canLaunch || projectId === undefined || revision === undefined || pending.current) return;
        const trigger = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        const current = generation.current;
        pending.current = true;
        setBusy(true);
        try {
            const options = await withActionNotification(client, "Open Unity", () => client.unityLaunchOptions(projectId, revision), false);
            if (current !== generation.current) return;
            if (options.exactMatchingInstallations.length === 1) {
                try {
                    await writeRequest("unityLaunch", projectId, options.exactMatchingInstallations[0]!.installationId, options.projectRevision);
                } finally {
                    if (current === generation.current) onLaunchSettled?.();
                }
            } else {
                const next: ProjectUnitySelection = { kind: options.exactMatchingInstallations.length === 0 ? "missing" : "choose", options, trigger };
                (onSelect ?? setSelection)(next);
            }
        } catch {
            // The action notification reports failures to read options or open Unity.
        } finally {
            if (current === generation.current) {
                pending.current = false;
                setBusy(false);
            }
        }
    };
    const desktop = useUnityWindowAction(client, project, () => void open(),
        !canLaunch || projectId === undefined || revision === undefined,
        busy, capabilityUnavailableTitle(canLaunch, capabilities.unityLaunch, t));
    return {
        busy,
        action: desktop.action,
        dialogs: selection === undefined ? null : <ProjectUnityDialog client={client} navigate={navigate} onLaunchSettled={onLaunchSettled}
            onClose={(restore = true) => { setSelection(undefined); if (restore) restoreDialogFocus(selection.trigger); }} project={project} selection={selection} />
    };
}

export function ProjectUnityDialog({ client, navigate, onClose, onLaunchSettled, project, selection }: {
    client: GuiRpcClient;
    navigate(path: string): void;
    onClose(restoreFocus?: boolean): void;
    onLaunchSettled?(): void;
    project: ProjectSnapshot;
    selection: ProjectUnitySelection;
}) {
    const { t } = useTranslation();
    const canLaunch = useCapability(capabilities.unityLaunch);
    const canMigrate = useCapability(capabilities.projectsUnityMigration);
    const [open, setOpen] = useState(true);
    const [busy, setBusy] = useState(false);
    const [installationId, setInstallationId] = useState("");
    const [error, setError] = useState<RpcError>();
    const pending = useRef(false);
    const active = useRef(false);
    useEffect(() => { active.current = true; return () => { active.current = false; }; }, []);
    const { projectId } = project;
    const { options } = selection;
    const writeRequest = useGuiWrite(client, projectId, installationId);
    const { windowIsActive } = useUnityWindowAction(client, project, () => {}, true, busy);

    const confirm = async () => {
        if (!canLaunch || projectId === undefined || pending.current || windowIsActive
            || !options.exactMatchingInstallations.some((item) => item.installationId === installationId)) return;
        pending.current = true;
        setBusy(true);
        setError(undefined);
        try {
            await writeRequest("unityLaunch", projectId, installationId, options.projectRevision);
            if (active.current) setOpen(false);
        } catch (caught: unknown) {
            if (active.current) setError(normalizeRpcError(caught));
        } finally {
            pending.current = false;
            if (active.current) {
                setBusy(false);
                onLaunchSettled?.();
            }
        }
    };

    if (selection.kind === "missing") return <Dialog onClose={() => onClose()} open title={t("Unity installation required")}>
        <p>{t("This project requires Unity {version}. No exact matching Unity installation was found.", { version: options.projectUnityVersion })}</p>
        <div className="dialog-actions">
            <DialogCloseButton variant="tonal">{t("Cancel")}</DialogCloseButton>
            <DialogCloseButton disabled={!canMigrate} afterClose={() => { onClose(false); navigate(`/projects/${projectId}/unity?afterMigration=open`); }} title={capabilityUnavailableTitle(canMigrate, capabilities.projectsUnityMigration, t)}>{t("Migrate Project…")}</DialogCloseButton>
        </div>
    </Dialog>;

    return <Dialog dismissible={!busy} onClose={() => onClose()} open={open} title={t("Choose Unity for this launch")}>
        <Select disabled={busy} label={t("Unity installation for this launch")} onChange={(value) => { setInstallationId(value); setError(undefined); }} options={[{ label: t("Choose an installation"), value: "" }, ...options.exactMatchingInstallations.map((item) => ({ label: `${item.unityVersion} · ${item.architecture} · ${displayPath(item.executablePath)}`, value: item.installationId }))]} value={installationId} />
        {error === undefined ? null : <div role="alert" data-notification-error={error.code}><p>{t(requestErrorMessage(error.code))}</p><code>{error.code}</code>{error.diagnosticId === undefined ? null : <p><code>{error.diagnosticId}</code></p>}</div>}
        <div className="dialog-actions">
            <DialogCloseButton disabled={busy} variant="text">{t("Cancel")}</DialogCloseButton>
            <Button disabled={!canLaunch || installationId.length === 0 || busy || windowIsActive} onClick={() => void confirm()} type="button">{t("Open Unity")}</Button>
        </div>
    </Dialog>;
}
