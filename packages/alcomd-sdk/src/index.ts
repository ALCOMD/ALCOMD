export const RPC_VERSION = 1 as const;

/** Disabled package identities from one repository, across all versions. */
export interface RepositoryPackageSettings {
    repositoryId: string;
    packageIds: string[];
}

/** Config1 package source preferences. Core normalizes and validates writes. */
export interface PackageSettings {
    showPrerelease: boolean;
    preferPrerelease: boolean;
    hiddenRepositoryIds: string[];
    hiddenRepositoryPackages: RepositoryPackageSettings[];
    hideLocalUserPackages: boolean;
}

/** Frozen dependency conflicts for a reviewed removal-only package plan. */
export interface PackageRemovalConflict {
    packageId: string;
    requiredBy: { packageId: string; range: string }[];
}

export const RPC_CAPABILITIES = {
    eventsLive: "events.live.v1",
    logsRead: "logs.read.v1",
    repositoriesListFiles: "repositories.list-files.v1",
    repositoriesListImport: "repositories.list-import.v1",
    unityHubOpen: "unity.hub.open.v1",
    packagesCandidates: "packages.candidates.v1",
    extensionsRemoteInstall: "extensions.remote-install.v1",
    extensionsLifecycle: "extensions.lifecycle.v1",
    extensionsPermissions: "extensions.permissions.v1",
    extensionsPermissionsRead: "extensions.permissions.read.v1",
    mcpRuntimeRead: "mcp.runtime.read.v1"
} as const;

export * from "./portable-ui.js";
export * from "./mcp-runtime.js";
export * from "./events.js";
export * from "./operation-logs.js";
export * from "./package-candidates.js";
export * from "./project-inventory.js";
export * from "./unity-hub.js";
export * from "./repository-list.js";
export * from "./templates.js";

export interface ClientInfo {
    name: string;
    version: string;
    instanceId: string;
}

export interface ExtensionPermissionGrant {
    permission: "background.run" | "projects.read" | "projects.manage" | "repositories.manage" | "mcp.connections.read" | "mcp.requests.read" | "mcp.subscription-streams.read" | "repositories.read" | "packages.read" | "packages.manage" | "operations.read" | "operations.cancel" | "unity.sessions.read" | "local-ipc.connect";
    resourceKind: "Extension" | "Global" | "LocalIpcTarget";
    resourceId: string;
}

export interface ExtensionPermissionsListParams {
    extensionId: string;
    cursor?: string;
    limit?: number;
}

export interface ExtensionInstallationTerms { title: string; text: string }
export interface ExtensionInstallConsent {
    planFingerprint: string;
    installationTermsAccepted: boolean;
    requiredPermissionsAccepted: boolean;
}

export interface ExtensionPermissionsListResult {
    availablePermissions: ExtensionPermissionGrant["permission"][];
    extensionId: string;
    grantRevision: number;
    requiredPermissions: string[];
    optionalPermissions: string[];
    grants: ExtensionPermissionGrant[];
    nextCursor?: string;
}

export interface HelloRequest {
    rpcVersion: typeof RPC_VERSION;
    client: ClientInfo;
    capabilities: string[];
}

export interface HelloResponse {
    rpcVersion: typeof RPC_VERSION;
    daemonVersion: string;
    capabilities: string[];
    dataSchema: 1;
    configSchema: 1;
    extensionApi: {
        major: 1;
        world: "alcomd:extension/extension-v1@1.0.0";
    };
}

export * from "./extension-sources.js";

export type * from "./core-models.js";
export { SDK_METHODS, type NativeRpcMethods, type BackupCreateParams, type BackupCreateDefaultsParams, type BackupCreateDefaultsResult, type BackupRestoreParams, type BackupRestoreDefaultsParams, type BackupRestoreDefaultsResult } from "./sdk-methods.js";
export type { EventsListParams, EventsListResult, ProjectsApplyUnityMigrationParams, ProjectsListParams, UnityMigrationTarget } from "./sdk-methods.js";
export type {
    ClientCatalogDeclareParams, ClientCatalogDeclareResult, ClientCatalogEntry, ClientCatalogKind,
    ClientCatalogListParams, ClientCatalogListResult, ClientCatalogStatus, ClientCatalogTransport,
    ClientConnectionSummary, ClientConnectionsListParams, ClientConnectionsListResult
} from "./client-registry.js";
