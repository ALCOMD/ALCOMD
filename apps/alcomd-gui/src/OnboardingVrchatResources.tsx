import { useEffect, useRef, useState } from "react";
import type { ExtensionResult, Operation } from "@alcomd/sdk";
import { capabilities, useCapability } from "./capabilities";
import { ExtensionActions, ExtensionInstallPanel, OperationFollow } from "./CoreActions";
import { useTranslation } from "./i18n";
import { Button, Progress } from "./Material";
import type { SaveOnboarding } from "./Onboarding";
import type { PendingOnboardingInstall } from "./onboarding-progress";
import { normalizeRequestError, operationRequestOutcomeUnknown, requestErrorMessage, writeRecoveryError } from "./request-errors";
import type { GuiRpcClient } from "./rpc";
import { UtilityActionDialog } from "./UtilityActionDialog";

const extensionId = "com.vrclearn.alcomd-vrchat-resources";
const officialSource = `https://alcomd.github.io/alcomd-vrchat-resources/${extensionId}/index.json`;

async function readInstallation(client: GuiRpcClient): Promise<ExtensionResult | null> {
    let cursor: string | undefined;
    do {
        const page = await client.extensionsList(cursor);
        if (page.extensions.some((extension) => extension.extensionId === extensionId)) {
            return client.extensionGet(extensionId);
        }
        cursor = page.nextCursor ?? undefined;
    } while (cursor !== undefined);
    return null;
}

export function OnboardingVrchatResources({ client, onBusyChange, onReadyChange, pendingInstall, save }: {
    client: GuiRpcClient;
    onBusyChange(busy: boolean): void;
    onReadyChange(ready: boolean): void;
    pendingInstall: PendingOnboardingInstall | null;
    save: SaveOnboarding;
}) {
    const { t } = useTranslation();
    const canRead = useCapability(capabilities.extensionsLifecycle);
    const canInstall = useCapability(capabilities.extensionsRemoteInstall);
    const [installation, setInstallation] = useState<ExtensionResult | null>();
    const [readError, setReadError] = useState(false);
    const [writeError, setWriteError] = useState<string>();
    const [open, setOpen] = useState(false);
    const [recovering, setRecovering] = useState(false);
    const [enabling, setEnabling] = useState(false);
    const [generation, setGeneration] = useState(0);
    const recoveringRef = useRef(false);
    const settling = useRef<string | undefined>(undefined);
    const refresh = () => {
        setInstallation(undefined);
        setReadError(false);
        setGeneration((value) => value + 1);
    };

    useEffect(() => {
        if (!canRead) return;
        let active = true;
        void readInstallation(client).then((value) => {
            if (active) setInstallation(value);
        }).catch(() => { if (active) setReadError(true); });
        return () => { active = false; };
    }, [canRead, client, generation]);
    useEffect(() => {
        onBusyChange(open || recovering || enabling);
        return () => onBusyChange(false);
    }, [onBusyChange, open, recovering, enabling]);

    const recordOperation = async (planId: string, operationId: string) => {
        await save((previous) => previous.pendingInstall?.planId === planId
            ? { ...previous, pendingInstall: { ...previous.pendingInstall, operationId } }
            : previous);
    };
    const clearAttempt = async (planId: string) => {
        await save((previous) => previous.pendingInstall?.planId === planId ? { ...previous, pendingInstall: null } : previous);
    };
    const completeOperation = async (operation: Operation) => {
        if (pendingInstall === null || settling.current === operation.operationId ||
            (operation.state !== "succeeded" && operation.state !== "failed" && operation.state !== "cancelled")) return;
        settling.current = operation.operationId;
        refresh();
        try {
            await clearAttempt(pendingInstall.planId);
            if (operation.state !== "succeeded") setWriteError(operation.errorCode ?? "onboarding_resource_interrupted");
        } catch {
            setWriteError("onboarding_save_failed");
        }
    };
    const resumeInstall = async (pending: PendingOnboardingInstall) => {
        if (recoveringRef.current || !canInstall) return;
        recoveringRef.current = true;
        setRecovering(true);
        setWriteError(undefined);
        try {
            const existing = await readInstallation(client);
            if (existing !== null) {
                setInstallation(existing);
                await clearAttempt(pending.planId);
                return;
            }
            const { planId, planFingerprint, installationTermsAccepted, requiredPermissionsAccepted } = pending;
            const accepted = await client.extensionApplyInstall(planId,
                { planFingerprint, installationTermsAccepted, requiredPermissionsAccepted }, planId).catch(async (caught: unknown) => {
                const error = writeRecoveryError(normalizeRequestError(caught), true);
                if (!operationRequestOutcomeUnknown(error)) await clearAttempt(planId);
                throw error;
            });
            await recordOperation(planId, accepted.operationId);
        } catch (caught) {
            setWriteError(typeof caught === "string" ? caught : normalizeRequestError(caught).code);
            refresh();
        } finally {
            recoveringRef.current = false;
            setRecovering(false);
        }
    };

    const runningOperation = pendingInstall?.operationId ?? undefined;
    const ready = installation?.extension.desiredState === "enabled" && installation.extension.quarantineState !== "quarantined";
    useEffect(() => { onReadyChange(ready); return () => onReadyChange(false); }, [onReadyChange, ready]);
    return <div className="onboarding-resources">
        <p>{t("VRChat Resources provides official and curated VRChat repositories, plus avatar and world project templates.")}</p>
        {writeError && <p role="alert">{t(writeError === "onboarding_save_failed" ? "Could not save setup progress. Try again."
            : writeError === "onboarding_resource_interrupted" ? "The extension installation was interrupted." : requestErrorMessage(writeError))}</p>}
        {runningOperation !== undefined ? <OperationFollow client={client} title={t("Install extension")} operationId={runningOperation}
            onSnapshot={(operation) => void completeOperation(operation)} /> : null}
        {runningOperation === undefined && (readError ? <div>
            <p role="alert">{t("Could not check whether VRChat Resources is installed.")}</p>
            <Button variant="text" onClick={refresh}>{t("Retry")}</Button>
        </div> : !canRead ? <p>{t("Extension management is unavailable on this connection.")}</p>
            : installation === undefined ? <Progress label={t("Loading")} />
            : ready ? <p role="status">{t("VRChat Resources is ready.")}</p>
            : installation !== null ? <ExtensionActions client={client} extension={installation.extension}
                activationConsent={installation.activationConsent} enableOnly onChanged={refresh} onBusyChange={setEnabling} />
            : pendingInstall !== null && !open ? <div>
                <p>{t("A reviewed installation is pending. Retry to check its result and continue the same request.")}</p>
                <Button variant="tonal" disabled={recovering || !canInstall} onClick={() => void resumeInstall(pendingInstall)}>{t("Retry")}</Button>
            </div> : <Button variant="tonal" disabled={!canInstall || open} onClick={() => {
                setWriteError(undefined);
                setOpen(true);
            }}>{t("Install VRChat Resources")}</Button>)}
        {open && <UtilityActionDialog title={t("Install VRChat Resources")} onClose={() => { setOpen(false); refresh(); }} wide>
            <ExtensionInstallPanel client={client} initialUrl={officialSource}
                pinnedSource={{
                    extensionId,
                    submitting: async (planId, consent) => {
                        await save((previous) => ({ ...previous, pendingInstall: { planId, ...consent, operationId: null } }));
                    },
                    accepted: recordOperation,
                    rejected: clearAttempt
                }} />
        </UtilityActionDialog>}
    </div>;
}
