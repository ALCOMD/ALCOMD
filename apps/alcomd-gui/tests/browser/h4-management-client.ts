import type { ExtensionPermissionGrant, ExtensionRecord } from "@alcomd/sdk";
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
type ManagementGrant = ExtensionPermissionGrant;
interface ManagementFixture {
    requests: ManagementRequest[];
    pending: PendingManagementRequest[];
    lastOperationId?: string;
    failNext(method: string, code: string): void;
    hold(method: string, held: boolean): void;
    release(method: string, code?: string): boolean;
    complete(state: "succeeded" | "failed" | "cancelled", errorCode?: string): void;
    setGrants(extensionId: string, values: ManagementGrant[]): void;
    setDesired(extensionId: string, desiredState: "enabled" | "installed_disabled"): void;
}

declare global { interface Window { h4Management: ManagementFixture } }

/** Opt-in public DTO fixture. It never reads or writes the native Core environment. */
export function withH4ManagementClient(base: GuiRpcClient, query: URLSearchParams): GuiRpcClient {
    const onboarding = query.get("onboarding-fixture");
    const onboardingSource = `https://alcomd.github.io/alcomd-vrchat-resources/${ONBOARDING_VRCHAT}/index.json`;
    const addedId = onboarding === null || onboarding === "wrong-source" ? H4_ADDED : ONBOARDING_VRCHAT;
    const hash = "a".repeat(64);
    const localTarget = "b".repeat(64);
    const runtimePermissions: ManagementGrant["permission"][] = ["mcp.connections.read", "mcp.requests.read"];
    const providerPermissions: ManagementGrant["permission"][] = ["repositories.read", "packages.read", "packages.manage", "operations.read", "operations.cancel", "projects.read"];
    const resourcePermissions = ["projects.manage", "repositories.manage"] as const;
    const toolPreviews: import("@alcomd/sdk").McpToolPreview[] = query.has("m8-tool-provider") ? [
        { name: "alcomd_ext_aaaaaaaaaaaaaaaaaaaa_echo", title: "Echo text", description: "Compute a result without Core business access.", requiredPermissions: [], effect: "pure" },
        { name: "alcomd_ext_aaaaaaaaaaaaaaaaaaaa_apply", title: "Review".repeat(48), description: "LongDescription".repeat(48), requiredPermissions: ["packages.manage"], effect: "apply" }
    ] : [];
    const extensions = new Map<string, ExtensionRecord>();
    for (const id of [H4_ALPHA, H4_BETA, H4_GAMMA]) extensions.set(id, record(id));
    if (onboarding === "enabled" || onboarding === "disabled") {
        const entry = record(ONBOARDING_VRCHAT);
        if (onboarding === "disabled") {
            entry.desiredState = "installed_disabled";
            entry.runtimeState = "stopped";
        }
        extensions.set(ONBOARDING_VRCHAT, entry);
    }
    const scopedActivation = query.has("m9-activation");
    if (scopedActivation) {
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
    const grants = new Map<string, ManagementGrant[]>();
    for (const id of extensions.keys()) grants.set(id, query.has("m8-mcp-permissions") || query.has("m8-tool-provider") ? [] : [
        { permission: "background.run", resourceKind: "Extension", resourceId: id },
        { permission: "projects.read", resourceKind: "Global", resourceId: "*" }
    ]);
    if (scopedActivation) grants.set(H4_ALPHA, []);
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
        setGrants(extensionId, values) {
            const extension = installed(extensionId);
            grants.set(extensionId, structuredClone(values));
            extension.grantRevision += 1;
            browserCoreEvents.invalidateExtensions();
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
                if (task.plan.action === "install") extensions.set(task.plan.extensionId, { ...record(task.plan.extensionId), desiredState: "installed_disabled", runtimeState: "stopped" });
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
            grantRevision: 3, lifecycleGeneration: 2, revision: 4, ui: { protocol: "portable-v1" } };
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
    function plan(action: "install" | "uninstall", extensionId: string, dataDisposition: string): ExtensionPlan {
        const result: ExtensionPlan = { resources: { repositories: [], templates: [] }, cliCommands: [], mcpTools: action === "install" ? structuredClone(toolPreviews) : [], planId: `00000000-0000-4000-8000-${String(800 + ++nextPlan).padStart(12, "0")}`, action,
            state: "unapplied", sourceKind: action === "install" ? "local_owner_selected" : "not_applicable", extensionId,
            version: "1.0.0", apiMajor: 1, profileVersion: 1, packageDigest: hash,
            dataDisposition, planFingerprint: hash, uiProtocol: "portable-v1",
            requiredPermissions: query.has("h4-no-required") || (extensionId === ONBOARDING_VRCHAT && !query.has("onboarding-required")) ? [] : query.has("m8-tool-provider") ? ["repositories.read"] : ["projects.read"], optionalPermissions: query.has("m8-tool-provider") ? providerPermissions.filter((p) => p !== "repositories.read") : ["background.run"],
            ...(query.has("h4-terms") ? { installationTerms: { title: "Fixture usage terms", text: "Use this extension only with disposable test data.\n".repeat(query.has("h4-long-terms") ? 400 : 1) } } : {}) };
        plans.set(result.planId, result);
        return structuredClone(result);
    }
    const receipts = new Map<string, { planId: string; action: string; operationId: string }>();
    function accept(planId: string, action: "install" | "uninstall", key: string) {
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
            createdAtMs: 1_700_000_000_000, updatedAtMs: 1_700_000_001_000, progress: { phase: action === "install" ? "source_verified" : "grants_revoked" } } });
        receipts.set(key, { planId, action, operationId });
        fixture.lastOperationId = operationId;
        browserCoreEvents.emit("operation", operationId, "operation.created", 1);
        if (action === "uninstall") {
            const current = installed(reviewed.extensionId);
            grants.set(reviewed.extensionId, []);
            extensions.set(reviewed.extensionId, { ...current, desiredState: "uninstalling", runtimeState: "stopped", grantRevision: current.grantRevision + 1 });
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
            return { ...status, capabilities: [...new Set([...status.capabilities, "extensions.permissions.read.v1", "extensions.remote-install.v1"])] };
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
            const consent = (scopedActivation && extensionId === H4_ALPHA) || (query.has("onboarding-activation") && extensionId === ONBOARDING_VRCHAT)
                ? { activationConsent: { packageDigest: hash, targets: ["Discord desktop (discord · discord.exe · Discord Inc.)"] } }
                : {};
            const extension = installed(extensionId);
            const installationSource = extensionId === ONBOARDING_VRCHAT ? { url: onboardingSource, version: extension.version } : undefined;
            return response("extensions.get", { extension: structuredClone(extension), installationSource, mcpTools: structuredClone(toolPreviews), cliCommands: [], ...consent });
        },
        async extensionPermissionsList(extensionId, cursor) {
            log("extensions.permissions.list", { extensionId, ...(cursor === undefined ? {} : { cursor }) });
            const extension = installed(extensionId);
            const parts = cursor?.split(":");
            if (parts !== undefined && (parts[0] !== extensionId || Number(parts[1]) !== extension.grantRevision)) throw { code: "revision_conflict" };
            const offset = parts === undefined ? 0 : Number(parts[2]);
            const all = grants.get(extensionId) ?? [];
            const page = all.slice(offset, offset + 1);
            const availablePermissions: ManagementGrant["permission"][] = ["background.run", "projects.read", ...resourcePermissions, "mcp.connections.read", "mcp.requests.read", "mcp.subscription-streams.read", "repositories.read", "packages.read", "packages.manage", "operations.read", "operations.cancel"];
            if (scopedActivation) availablePermissions.push("unity.sessions.read", "local-ipc.connect");
            return response("extensions.permissions.list", { availablePermissions, extensionId, grantRevision: extension.grantRevision,
                requiredPermissions: query.has("m8-tool-provider") || query.has("m8-mcp-permissions") ? [] : ["projects.read"], optionalPermissions: scopedActivation && extensionId === H4_ALPHA ? ["background.run", "unity.sessions.read", "local-ipc.connect"] : query.has("m8-runtime-permissions") ? runtimePermissions : query.has("m8-tool-provider") ? providerPermissions : query.has("m8-mcp-permissions") ? ["mcp.connections.read", "mcp.requests.read", "projects.read"] : ["background.run"], grants: structuredClone(page),
                ...(offset + page.length < all.length ? { nextCursor: `${extensionId}:${extension.grantRevision}:${offset + page.length}` } : {}) });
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
        async extensionPlanInstallFromSource(url, version, expectedSourceFingerprint) {
            log("extensions.planInstallFromSource", { url, version, expectedSourceFingerprint });
            const reviewed = plan("install", addedId, "not_applicable");
            reviewed.sourceKind = "remote_extension_source"; reviewed.version = version; reviewed.installationSource = { url, version };
            if (onboarding !== null) reviewed.resources = { repositories: ["VRChat Official", "VRChat Curated"], templates: ["Avatar", "World"] };
            return response("extensions.planInstallFromSource", { plan: reviewed });
        },
        async extensionPlanInstall(packagePath, expectedRevision) {
            log("extensions.planInstall", { packagePath, expectedRevision });
            if (expectedRevision !== 0) throw { code: "revision_conflict" };
            if (extensions.has(H4_ADDED)) throw { code: "extension_already_installed" };
            return response("extensions.planInstall", { plan: plan("install", H4_ADDED, "not_applicable") });
        },
        async extensionApplyInstall(planId, consent, idempotencyKey) {
            log("extensions.applyInstall", { planId, consent, idempotencyKey });
            const reviewed = plans.get(planId)!;
            if (consent.planFingerprint !== reviewed.planFingerprint) throw { code: "extension_plan_stale" };
            if ((reviewed.installationTerms !== undefined && !consent.installationTermsAccepted) || (reviewed.requiredPermissions.length > 0 && !consent.requiredPermissionsAccepted)) throw { code: "permission_denied" };
            return response("extensions.applyInstall", accept(planId, "install", idempotencyKey));
        },
        async extensionEnable(extensionId, expectedRevision, activationPackageDigest) {
            log("extensions.enable", { extensionId, expectedRevision, ...(activationPackageDigest === undefined ? {} : { activationPackageDigest }) });
            await response("extensions.enable", undefined);
            const extension = installed(extensionId);
            if (extension.revision !== expectedRevision) throw { code: "revision_conflict" };
            if (scopedActivation && extensionId === H4_ALPHA && activationPackageDigest !== hash) throw { code: "permission_denied" };
            const updated: ExtensionRecord = { ...extension, desiredState: "enabled", quarantineState: "clear", runtimeState: "running", revision: extension.revision + 1 };
            if (scopedActivation && extensionId === H4_ALPHA) {
                updated.grantRevision += 1;
                grants.set(extensionId, [
                    { permission: "background.run", resourceKind: "Extension", resourceId: extensionId },
                    { permission: "projects.read", resourceKind: "Global", resourceId: "*" },
                    { permission: "unity.sessions.read", resourceKind: "Global", resourceId: "*" },
                    { permission: "local-ipc.connect", resourceKind: "LocalIpcTarget", resourceId: localTarget }
                ]);
            }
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
        async extensionSetGrant(extensionId, permission, resourceKind, resourceId, expectedGrantRevision) {
            log("extensions.setGrant", { extensionId, permission, resourceKind, resourceId, expectedGrantRevision });
            await response("extensions.setGrant", undefined);
            const extension = installed(extensionId);
            if (extension.grantRevision !== expectedGrantRevision) throw { code: "revision_conflict" };
            const isGlobal = (value: string): value is ManagementGrant["permission"] => ["projects.read", ...runtimePermissions, ...providerPermissions, ...resourcePermissions].some((item) => item === value);
            const global = isGlobal(permission);
            if ((!global && permission !== "background.run") || (resourceKind !== "Global" && resourceKind !== "Extension")) throw { code: "invalid_request" };
            if (global ? resourceKind !== "Global" || resourceId !== "*" : resourceKind !== "Extension" || resourceId !== extensionId) throw { code: "extension_scope_denied" };
            const current = grants.get(extensionId) ?? [];
            if (!current.some((grant) => grant.permission === permission && grant.resourceKind === resourceKind && grant.resourceId === resourceId)) current.push({ permission, resourceKind, resourceId });
            grants.set(extensionId, current);
            extension.grantRevision += 1;
            return { extensionId, grantRevision: extension.grantRevision, state: "granted", replayed: false };
        },
        async extensionRevokeGrant(extensionId, permission, resourceKind, resourceId, expectedGrantRevision) {
            log("extensions.revokeGrant", { extensionId, permission, resourceKind, resourceId, expectedGrantRevision });
            await response("extensions.revokeGrant", undefined);
            const extension = installed(extensionId);
            if (extension.grantRevision !== expectedGrantRevision) throw { code: "revision_conflict" };
            grants.set(extensionId, (grants.get(extensionId) ?? []).filter((grant) => grant.permission !== permission || grant.resourceKind !== resourceKind || grant.resourceId !== resourceId));
            extension.grantRevision += 1;
            if (scopedActivation && resourceId === localTarget) {
                extension.desiredState = "installed_disabled";
                extension.runtimeState = "stopped";
                extension.revision += 1;
            }
            return { extensionId, grantRevision: extension.grantRevision, state: "revoked", replayed: false };
        }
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
