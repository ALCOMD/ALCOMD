import type { ExtensionRecord, ExtensionResult, Operation } from "@alcomd/sdk";
import type { CoreEvents } from "./core-events";
import { stableInstallVersions } from "./CoreActions";
import type { PendingOnboardingInstall } from "./onboarding-progress";
import { normalizeRequestError, operationRequestOutcomeUnknown, writeRecoveryError } from "./request-errors";
import type { GuiRpcClient } from "./rpc";

const extensionId = "com.vrclearn.alcomd-vrchat-resources";
const officialSource = `https://alcomd.github.io/alcomd-vrchat-resources/${extensionId}/index.json`;
const isTerminal = (operation: Operation) => ["succeeded", "failed", "cancelled"].includes(operation.state);

async function readInstallation(client: GuiRpcClient): Promise<ExtensionResult | null> {
    try {
        return await client.extensionGet(extensionId);
    } catch (caught) {
        if (normalizeRequestError(caught).code === "extension_not_installed") return null;
        throw caught;
    }
}

async function waitForInstall(client: GuiRpcClient, events: CoreEvents | undefined, operationId: string, signal: AbortSignal) {
    signal.throwIfAborted();
    if (events === undefined) {
        const operation = await client.operationGet(operationId);
        if (!isTerminal(operation)) throw { code: "onboarding_install_pending" };
        return operation;
    }
    let release: (() => void) | undefined;
    let abort: (() => void) | undefined;
    try {
        return await new Promise<Operation>((resolve, reject) => {
            abort = () => reject(signal.reason);
            signal.addEventListener("abort", abort, { once: true });
            const update = () => {
                const { value, error } = events.operationSnapshot(operationId);
                if (value && isTerminal(value)) resolve(value);
                else if (error) reject(error);
            };
            release = events.observeOperation(operationId, update);
            update();
        });
    } finally {
        if (abort !== undefined) signal.removeEventListener("abort", abort);
        release?.();
    }
}

export async function setupVrchatResources({ client, events, pendingInstall, savePending, enable, canInstall, signal }: {
    client: GuiRpcClient;
    events: CoreEvents | undefined;
    pendingInstall: PendingOnboardingInstall | null;
    savePending(value: PendingOnboardingInstall | null): Promise<void>;
    enable(extension: ExtensionRecord): Promise<ExtensionResult>;
    canInstall: boolean;
    signal: AbortSignal;
}) {
    let installation = await readInstallation(client);
    let operationId = pendingInstall?.operationId ?? undefined;
    if (installation === null && operationId === undefined) {
        if (!canInstall) throw { code: "capability_required" };
        let pending = pendingInstall;
        if (pending === null) {
            const source = await client.extensionInspectSource(officialSource);
            const version = stableInstallVersions(source)[0];
            if (source.extensionId !== extensionId || source.url !== officialSource || version === undefined) throw { code: "extension_source_invalid" };
            signal.throwIfAborted();
            const { plan } = await client.extensionPlanInstallFromSource(source.url, version.version, source.sourceFingerprint);
            if (plan.extensionId !== extensionId || plan.version !== version.version || plan.installationSource?.url !== officialSource) throw { code: "extension_source_invalid" };
            if (plan.installationTerms !== undefined || plan.requiredPermissions.length > 0) throw { code: "onboarding_extension_review_required" };
            pending = {
                planId: plan.planId, planFingerprint: plan.planFingerprint, operationId: null,
                installationTermsAccepted: false, requiredPermissionsAccepted: false,
            };
            signal.throwIfAborted();
            await savePending(pending);
        }
        const { planId, planFingerprint, installationTermsAccepted, requiredPermissionsAccepted } = pending;
        if (installationTermsAccepted || requiredPermissionsAccepted) throw { code: "onboarding_extension_review_required" };
        signal.throwIfAborted();
        const accepted = await client.extensionApplyInstall(planId,
            { planFingerprint, installationTermsAccepted, requiredPermissionsAccepted }, planId).catch(async (caught: unknown) => {
            const error = writeRecoveryError(normalizeRequestError(caught), pendingInstall !== null);
            if (!operationRequestOutcomeUnknown(error) && !signal.aborted) await savePending(null);
            throw error;
        });
        signal.throwIfAborted();
        operationId = accepted.operationId;
        await savePending({ ...pending, operationId });
    }
    if (operationId !== undefined) {
        const operation = await waitForInstall(client, events, operationId, signal);
        signal.throwIfAborted();
        if (operation.kind !== "extensions.install") throw { code: "internal_error" };
        if (operation.state !== "succeeded") {
            await savePending(null);
            throw { code: operation.errorCode ?? "onboarding_extension_interrupted" };
        }
        installation = await readInstallation(client);
    }
    signal.throwIfAborted();
    if (installation === null) throw { code: "extension_not_installed" };
    const { extension } = installation;
    if (extension.quarantineState === "clear" && extension.desiredState === "enabled") return;
    if (installation.installationSource?.url !== officialSource || extension.quarantineState !== "clear"
        || extension.desiredState !== "installed_disabled" || installation.activationConsent !== undefined) {
        throw { code: "onboarding_extension_review_required" };
    }
    await enable(extension);
}
