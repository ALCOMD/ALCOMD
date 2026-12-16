import type { ExtensionRecord } from "@alcomd/sdk";
import type { ExtensionPlan, Operation } from "../../src/core-models";
import type { GuiRpcClient } from "../../src/rpc";
import { browserCoreEvents } from "./core-events-client";

export const H4_ALPHA = "com.example.alpha";
export const H4_BETA = "com.example.beta";
export const H4_GAMMA = "com.example.gamma";
export const H4_ADDED = "com.example.added";
export const ONBOARDING_VRCHAT = "com.vrclearn.alcomd-vrchat-resources";
export const ONBOARDING_OPERATION = "00000000-0000-4000-8000-000000000920";

interface ManagementRequest { method: string; params: Record<string, unknown> }
interface PendingManagementRequest { method: string; resolve(): void; reject(code: string): void }
interface ManagementFixture {
    requests: ManagementRequest[];
    pending: PendingManagementRequest[];
    lastOperationId?: string;
    failNext(method: string, code: string): void;
    hold(method: string, held: boolean): void;
    release(method: string, code?: string): boolean;
    complete(state: "succeeded" | "failed" | "cancelled", errorCode?: string): void;
    setDesired(extensionId: string, desiredState: "enabled" | "installed_disabled"): void;
}

declare global { interface Window { h4Management: ManagementFixture } }

/** Opt-in public DTO fixture. It never reads or writes the native Core environment. */
export function withH4ManagementClient(base: GuiRpcClient, query: URLSearchParams): GuiRpcClient {
    const onboarding = query.get("onboarding-fixture");
    const onboardingSource = `https://alcomd.github.io/alcomd-vrchat-resources/${ONBOARDING_VRCHAT}/index.json`;
    const addedId = onboarding === null || onboarding === "wrong-source" ? H4_ADDED : ONBOARDING_VRCHAT;
    const hash = "a".repeat(64);
    const toolPreviews: import("@alcomd/sdk").ExtensionEntry[] = query.has("m8-tool-provider") ? [
        { name: "echo", title: "Echo text", description: "Compute a result without Core business access.", inputSchema: { type: "object" }, outputSchema: { type: "string" } },
        { name: "apply", title: "Review".repeat(48), description: "LongDescription".repeat(48), inputSchema: { type: "object" }, outputSchema: { type: "object" } }
    ] : [];
    const extensions = new Map<string, ExtensionRecord>();
    for (const id of [H4_ALPHA, H4_BETA, H4_GAMMA]) extensions.set(id, record(id));
    if (query.has("h4-resource-update")) {
        extensions.set(H4_ALPHA, {
            ...record(H4_ALPHA), runMode: "resource", runtimeState: "stopped",
            pages: [], cliCommands: [], mcpTools: [],
            resources: { repositories: ["https://old.invalid/source.json"], templates: ["avatar"] }
        });
    }
    if (onboarding === "enabled" || onboarding === "disabled") {
        const entry = record(ONBOARDING_VRCHAT);
        if (onboarding === "disabled") {
            entry.desiredState = "installed_disabled";
            entry.runtimeState = "stopped";
        }
        extensions.set(ONBOARDING_VRCHAT, entry);
    }
    if (query.has("h4-disabled")) {
        const alpha = extensions.get(H4_ALPHA)!;
        alpha.desiredState = "installed_disabled";
        alpha.runtimeState = "stopped";
    }
    if (query.has("h4-quarantined")) {
        const alpha = extensions.get(H4_ALPHA)!;
        alpha.quarantineState = "quarantined";
        alpha.runtimeState = "stopped";
    }
    const plans = new Map<string, ExtensionPlan>();
    const tasks = new Map<string, { operation: Operation; plan: ExtensionPlan }>();
    const held = new Set<string>();
    let failure: { method: string; code: string } | undefined;
    let nextPlan = 0;
    let nextOperation = 0;
    const fixture: ManagementFixture = {
        requests: [], pending: [],
        failNext(method, code) { failure = { method, code }; },
        hold(method, value) { if (value) held.add(method); else held.delete(method); },
        release(method, code) {
            const index = fixture.pending.findIndex((request) => request.method === method);
            if (index < 0) return false;
            const request = fixture.pending.splice(index, 1)[0]!;
            if (code === undefined) request.resolve(); else request.reject(code);
            return true;
        },
        setDesired(extensionId, desiredState) {
            const extension = installed(extensionId);
            extension.desiredState = desiredState;
            extension.runtimeState = desiredState === "enabled" ? "running" : "stopped";
            extension.revision += 1;
            browserCoreEvents.invalidateExtensions();
        },
        complete(state, errorCode) {
            const task = fixture.lastOperationId === undefined ? undefined : tasks.get(fixture.lastOperationId);
            if (task === undefined) throw new Error("No accepted fixture operation");
            task.operation = { ...task.operation, state, revision: task.operation.revision + 1, updatedAtMs: 1_700_000_002_000, completedAtMs: 1_700_000_002_000,
                ...(errorCode === undefined ? {} : { errorCode }) };
            if (state === "succeeded") {
                if (task.plan.action !== "uninstall") extensions.set(task.plan.extensionId, {
                    ...record(task.plan.extensionId), version: task.plan.version, packageDigest: task.plan.packageDigest,
                    desiredState: task.plan.enable ? "enabled" : "installed_disabled", runtimeState: "stopped"
                });
                else extensions.delete(task.plan.extensionId);
            }
            browserCoreEvents.invalidateExtensions();
            browserCoreEvents.emit("operation", task.operation.operationId, `operation.${state}`, task.operation.revision);
        }
    };
    window.h4Management = fixture;

    function record(extensionId: string): ExtensionRecord {
        const display = extensionId === H4_ALPHA && query.has("extension-localized-display")
            ? {
                displayName: "Alpha extension",
                description: "Original Alpha description",
                localizations: {
                    "zh-cn": { displayName: "Alpha 扩展" },
                    "zh-TW": { description: "另一地區簡介" },
                    "zh-SG": { description: "Alpha 扩展简介" }
                }
            }
            : { displayName: extensionId };
        return { extensionId, ...display, version: "1.0.0", apiMajor: 1, packageDigest: hash,
            desiredState: "enabled", quarantineState: "clear", runtimeState: "running",
            lifecycleGeneration: 2, revision: 4, archiveDigest: hash,
            runMode: extensionId === ONBOARDING_VRCHAT && !query.has("onboarding-native") ? "resource" : "on_demand",
            pages: extensionId === ONBOARDING_VRCHAT ? [] : [{ id: "main", title: "Workspace", components: ["section", "input", "button"] }, { id: "tools", title: "Utilities", components: ["table"] }],
            cliCommands: structuredClone(toolPreviews), mcpTools: structuredClone(toolPreviews), resources: { repositories: [], templates: [] } };
    }
    function log(method: string, params: Record<string, unknown>) { fixture.requests.push({ method, params: structuredClone(params) }); }
    function response<T>(method: string, value: T): Promise<T> {
        if (failure?.method === method) {
            const code = failure.code; failure = undefined;
            return Promise.reject({ code, message: "Fixture request refused.", diagnosticId: "h4-management-diagnostic" });
        }
        if (!held.has(method)) return Promise.resolve(value);
        return new Promise((resolve, reject) => fixture.pending.push({ method, resolve: () => resolve(value), reject: (code) => reject({ code, message: "Fixture request refused." }) }));
    }
    function installed(extensionId: string): ExtensionRecord {
        const extension = extensions.get(extensionId);
        if (extension === undefined) throw { code: "extension_not_installed", message: "Extension is not installed." };
        return extension;
    }
    function plan(action: "install" | "update" | "uninstall", extensionId: string, dataDisposition: ExtensionPlan["dataDisposition"]): ExtensionPlan {
        const result: ExtensionPlan = { resources: { repositories: [], templates: [] }, mcpTools: action === "install" ? structuredClone(toolPreviews) : [], planId: `00000000-0000-4000-8000-${String(800 + ++nextPlan).padStart(12, "0")}`, action,
            state: "unapplied", sourceKind: action === "install" ? "local_owner_selected" : "not_applicable", extensionId,
            version: "1.0.0", apiMajor: 1, profileVersion: 1, packageDigest: hash,
            dataDisposition, planFingerprint: hash, displayName: extensionId, enable: false,
            runMode: record(extensionId).runMode, archiveDigest: hash, pages: record(extensionId).pages,
            cliCommands: structuredClone(toolPreviews),
            ...(extensionId === ONBOARDING_VRCHAT ? {} : { target: "windows-x86_64" }),
            ...(query.has("h4-terms") ? { installationTerms: { title: "Fixture usage terms", text: "Use this extension only with disposable test data.\n".repeat(query.has("h4-long-terms") ? 400 : 1) } } : {}) };
        plans.set(result.planId, result);
        return result;
    }
    if (query.has("external")) plan("install", H4_ADDED, "not_applicable");
    const receipts = new Map<string, { planId: string; action: string; operationId: string }>();
    function accept(planId: string, action: "install" | "update" | "uninstall", key: string) {
        const receipt = receipts.get(key);
        if (receipt !== undefined) {
            if (receipt.planId !== planId || receipt.action !== action) throw { code: "idempotency_conflict" };
            return { operationId: receipt.operationId, replayed: true };
        }
        const reviewed = plans.get(planId);
        if (reviewed === undefined || reviewed.action !== action || reviewed.state !== "unapplied") throw { code: "revision_conflict" };
        reviewed.state = "applied";
        const operationId = `00000000-0000-4000-8000-${String(900 + ++nextOperation).padStart(12, "0")}`;
        tasks.set(operationId, { plan: reviewed, operation: { operationId, kind: `extensions.${action}`, state: "running", revision: 1,
            createdAtMs: 1_700_000_000_000, updatedAtMs: 1_700_000_001_000, progress: { revision: 0, overallPercent: action === "install" ? 5 : 15, phase: action === "install" ? "source_verified" : "draining" } } });
        receipts.set(key, { planId, action, operationId });
        fixture.lastOperationId = operationId;
        browserCoreEvents.emit("operation", operationId, "operation.created", 1);
        if (action === "uninstall") {
            const current = installed(reviewed.extensionId);
            extensions.set(reviewed.extensionId, { ...current, desiredState: "uninstalling", runtimeState: "stopped" });
        }
        return { operationId, replayed: false };
    }

    const methods: Partial<GuiRpcClient> = {
        operationsList(cursor, activeOnly = false) {
            log("operations.list", { cursor, activeOnly });
            const all = [...tasks.values()].map((task) => task.operation);
            const activeCount = all.filter((item) => !["succeeded", "failed", "cancelled"].includes(item.state)).length;
            return response("operations.list", { operations: all.filter((item) => !activeOnly || !["succeeded", "failed", "cancelled"].includes(item.state)), activeCount });
        },
        async systemStatus() {
            const status = await base.systemStatus();
            return { ...status, capabilities: [...new Set([...status.capabilities, "extensions.remote-install.v1"])] };
        },
        async projectsList(cursor) {
            log("projects.list", cursor === undefined ? {} : { cursor });
            return response("projects.list", await base.projectsList(cursor));
        },
        extensionsList(cursor) {
            log("extensions.list", cursor === undefined ? {} : { cursor });
            const last = cursor?.startsWith("h4-after:") ? cursor.slice("h4-after:".length) : undefined;
            const available = [...extensions.values()].sort((left, right) => left.extensionId.localeCompare(right.extensionId))
                .filter((extension) => last === undefined || extension.extensionId > last);
            const page = available.slice(0, 1);
            return response("extensions.list", { extensions: structuredClone(page), ...(available.length <= page.length ? {} : { nextCursor: `h4-after:${page[0]!.extensionId}` }) });
        },
        async extensionGet(extensionId) {
            log("extensions.get", { extensionId });
            const extension = installed(extensionId);
            const installationSource = extensionId === ONBOARDING_VRCHAT ? { url: onboardingSource, version: extension.version }
                : query.has("update-source") ? { url: "https://fixture.invalid/source.json", version: extension.version } : undefined;
            return response("extensions.get", { extension: structuredClone(extension), installationSource });
        },
        async extensionInspectSource(url) {
            log("extensions.inspectSource", { url });
            return response("extensions.inspectSource", {
                url, extensionId: addedId, sourceFingerprint: hash,
                versions: [
                    { version: "9.0.0", apiMajor: 2, displayName: "Unsupported example" },
                    { version: "2.0.0-beta.1", apiMajor: 1, displayName: "Preview example" },
                    {
                        version: "1.10.0", apiMajor: 1, displayName: "Online example", description: "SourceDescription".repeat(100),
                        localizations: {
                            "zh-Hant-HK": { description: "不同文字系統的文案" },
                            "zh-TW": { description: "另一個地區的文案" },
                            "ZH-cn": { displayName: "Localized example brand" },
                            "zh-SG": { description: "新加坡简介" },
                        },
                    },
                    { version: "1.2.0", apiMajor: 1, displayName: "Earlier example", description: "Original description" },
                ],
            });
        },
        async extensionPlanInstallFromSource(url, version, expectedSourceFingerprint, options) {
            log("extensions.planInstallFromSource", { url, version, expectedSourceFingerprint, ...options });
            const reviewed = plan("install", addedId, "not_applicable");
            reviewed.enable = options?.enable ?? false;
            reviewed.dataChoice = options?.dataChoice;
            if (version === "1.2.0") { reviewed.displayName = "Earlier example"; reviewed.description = "Original description"; }
            reviewed.sourceKind = "remote_extension_source"; reviewed.version = version; reviewed.installationSource = { url, version };
            if (onboarding !== null) reviewed.resources = { repositories: ["VRChat Official", "VRChat Curated"], templates: ["Avatar", "World"] };
            return response("extensions.planInstallFromSource", { plan: reviewed });
        },
        async extensionPlanInstall(packagePath, expectedRevision, options) {
            log("extensions.planInstall", { packagePath, expectedRevision, ...options });
            if (expectedRevision !== 0) throw { code: "revision_conflict" };
            if (extensions.has(H4_ADDED)) throw { code: "extension_already_installed" };
            const reviewed = plan("install", H4_ADDED, "not_applicable");
            reviewed.enable = options?.enable ?? false;
            reviewed.dataChoice = options?.dataChoice;
            return response("extensions.planInstall", { plan: reviewed });
        },
        async extensionInstall(params) {
            log("extensions.install", { ...params });
            const key = params.idempotencyKey;
            const existing = receipts.get(key);
            if (existing) return response("extensions.install", accept(existing.planId, "install", key));
            const item = plan("install", H4_ADDED, "not_applicable");
            item.enable = params.enable ?? false;
            item.dataChoice = params.dataChoice;
            if (params.version) item.version = params.version;
            return response("extensions.install", accept(item.planId, "install", key));
        },
        async extensionUpdate(params) {
            log("extensions.update", { ...params });
            const key = params.idempotencyKey;
            const existing = receipts.get(key);
            if (existing) return response("extensions.update", accept(existing.planId, "update", key));
            const current = installed(params.extensionId);
            if (params.expectedRevision !== undefined && params.expectedRevision !== current.revision) throw { code: "revision_conflict" };
            const item = plan("update", params.extensionId, "retain_data");
            item.enable = current.desiredState === "enabled";
            item.version = params.version ?? "1.1.0";
            return response("extensions.update", accept(item.planId, "update", key));
        },
        async extensionApplyInstall(planId, idempotencyKey) {
            log("extensions.applyInstall", { planId, idempotencyKey });
            return response("extensions.applyInstall", accept(planId, "install", idempotencyKey));
        },
        async extensionCheckUpdate({ extensionId }) {
            log("extensions.checkUpdate", { extensionId });
            installed(extensionId);
            return response("extensions.checkUpdate", {
                extensionId, url: "https://fixture.invalid/source.json", sourceFingerprint: hash,
                versions: [{ version: "1.1.0", apiMajor: 1, displayName: "Updated example" }]
            });
        },
        async extensionPlanUpdate(params) {
            log("extensions.planUpdate", { ...params });
            const current = installed(params.extensionId);
            if (params.expectedRevision !== current.revision) throw { code: "revision_conflict" };
            const reviewed = plan("update", params.extensionId, "retain_data");
            reviewed.version = params.version ?? "1.1.0";
            reviewed.dataChoice = params.dataChoice;
            reviewed.enable = current.desiredState === "enabled";
            reviewed.previousPackageDigest = current.packageDigest;
            reviewed.packageDigest = "b".repeat(64);
            reviewed.sourceKind = params.url ? "remote_extension_source" : "local_owner_selected";
            if (params.url) reviewed.installationSource = { url: params.url, version: reviewed.version };
            const nativeUpdate = query.has("h4-resource-update");
            reviewed.mcpTools = structuredClone(toolPreviews);
            if (nativeUpdate) {
                reviewed.runMode = "follow_core";
                reviewed.resources = { repositories: ["https://new.invalid/source.json"], templates: ["avatar"] };
            }
            reviewed.updateReview = {
                previousVersion: current.version, previousRunMode: current.runMode,
                ...(query.has("update-source") ? { previousSource: "https://fixture.invalid/source.json" } : {}),
                previousAuthor: "Fixture Studio", author: nativeUpdate ? "Fixture Labs" : "Fixture Studio",
                changedPages: nativeUpdate ? ["main", "tools"] : [],
                changedCliCommands: nativeUpdate ? ["echo", "apply"] : [],
                changedMcpTools: nativeUpdate ? ["echo", "apply"] : [],
                changedRepositories: nativeUpdate ? ["https://old.invalid/source.json", "https://new.invalid/source.json"] : [],
                changedTemplates: nativeUpdate ? ["avatar"] : []
            };
            return response("extensions.planUpdate", { plan: reviewed });
        },
        async extensionApplyUpdate(params) {
            log("extensions.applyUpdate", { ...params });
            return response("extensions.applyUpdate", accept(params.planId, "update", params.idempotencyKey));
        },
        async extensionEnable(extensionId, expectedRevision, options) {
            log("extensions.enable", { extensionId, expectedRevision, ...options });
            await response("extensions.enable", undefined);
            const extension = installed(extensionId);
            if (extension.revision !== expectedRevision || (extension.quarantineState === "quarantined" && !options.recover)) throw { code: "revision_conflict" };
            const updated: ExtensionRecord = { ...extension, desiredState: "enabled", quarantineState: "clear", runtimeState: "running", revision: extension.revision + 1 };
            extensions.set(extensionId, updated);
            return { extension: structuredClone(updated) };
        },
        async extensionDisable(extensionId, expectedRevision) {
            log("extensions.disable", { extensionId, expectedRevision });
            await response("extensions.disable", undefined);
            const extension = installed(extensionId);
            if (extension.revision !== expectedRevision) throw { code: "revision_conflict" };
            const updated: ExtensionRecord = { ...extension, desiredState: "installed_disabled", runtimeState: "stopped", revision: extension.revision + 1 };
            extensions.set(extensionId, updated);
            return { extension: structuredClone(updated) };
        },
        async extensionPlanUninstall(extensionId, expectedRevision, dataDisposition) {
            log("extensions.planUninstall", { extensionId, expectedRevision, dataDisposition });
            if (installed(extensionId).revision !== expectedRevision) throw { code: "revision_conflict" };
            return response("extensions.planUninstall", { plan: plan("uninstall", extensionId, dataDisposition) });
        },
        async extensionApplyUninstall(planId, idempotencyKey) {
            log("extensions.applyUninstall", { planId, idempotencyKey });
            return response("extensions.applyUninstall", accept(planId, "uninstall", idempotencyKey));
        },
        async operationGet(operationId) {
            log("operations.get", { operationId });
            const task = tasks.get(operationId);
            return task === undefined ? base.operationGet(operationId) : response("operations.get", structuredClone(task.operation));
        },
    };
    if (onboarding === "running") {
        const reviewed = plan("install", ONBOARDING_VRCHAT, "not_applicable");
        tasks.set(ONBOARDING_OPERATION, { plan: reviewed, operation: { operationId: ONBOARDING_OPERATION, kind: "extensions.install",
            state: "running", revision: 1, createdAtMs: 1_700_000_000_000, updatedAtMs: 1_700_000_001_000 } });
        fixture.lastOperationId = ONBOARDING_OPERATION;
    }
    return new Proxy(base, {
        get(target, property, receiver) {
            if (property in methods) return methods[property as keyof GuiRpcClient];
            const value: unknown = Reflect.get(target, property, receiver);
            return typeof value === "function" ? value.bind(target) : value;
        }
    });
}
