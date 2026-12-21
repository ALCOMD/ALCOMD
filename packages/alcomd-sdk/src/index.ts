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
    extensionsPages: "extensions.pages.v1",
    mcpRuntimeRead: "mcp.runtime.read.v1"
} as const;

export * from "./extensions.js";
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

export interface RpcError {
    code: string;
    message: string;
    diagnosticId?: string;
    data?: unknown;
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
        protocol: 1;
    };
}

export * from "./extension-sources.js";

export type * from "./core-models.js";
export { extensionTaskResult } from "./core-models.js";
export { SDK_METHODS, type NativeRpcMethods, type BackupCreateParams, type BackupCreateDefaultsParams, type BackupCreateDefaultsResult, type BackupRestoreParams, type BackupRestoreDefaultsParams, type BackupRestoreDefaultsResult } from "./sdk-methods.js";
export type { EventsListParams, EventsListResult, ProjectsApplyUnityMigrationParams, ProjectsListParams, UnityMigrationTarget } from "./sdk-methods.js";
export type {
    ClientCatalogDeclareParams, ClientCatalogDeclareResult, ClientCatalogEntry, ClientCatalogKind,
    ClientCatalogListParams, ClientCatalogListResult, ClientCatalogStatus, ClientCatalogTransport,
    ClientConnectionSummary, ClientConnectionsListParams, ClientConnectionsListResult
} from "./client-registry.js";

export type ImportSource = "vcc" | "alcom" | "vrc-get" | "alcomd3-beta" | "alcomd3";
export type ImportCategory = "projects" | "resources" | "templates" | "settings" | "theme";
export interface ProductUpdateDownloadParams { version: string }
export interface ProductUpdateInstallParams { version: string; confirm: true }
export type ProductUpdateStatus =
    | { state: "unsupported" | "idle" | "checking" | "current" | "downloading" | "failed" | "installFailed" | "installing" | "installerOpen" | "restarting" | "microsoftStore" | "windowsInstaller" | "debianPackage" | "macosBundle" }
    | { state: "available"; version: string; bytes?: number }
    | { state: "ready"; version: string; installer: boolean };

export interface ImportPreviewParams { source: ImportSource; category: ImportCategory; sourceRoot: string }
export interface ImportApplyParams extends ImportPreviewParams { planDigest: string }
export type ImportPreviewResult = { source: ImportSource; planDigest: string } & (
    | { category: "projects"; projects: number; unityInstallations: number; favoriteProjects: number; projectsWithLaunchArguments: number }
    | { category: "resources"; repositories: number; localPackages: number }
    | { category: "templates"; templates: number; archives: number; skippedDerived: number }
    | { category: "settings"; groups: string[] }
    | { category: "theme"; appearanceMode: "system" | "dark" | "light" }
);
export interface ImportApplyResult {
    planDigest: string;
    merged: { templatesConfirmed: number } | {
        projectsConfirmed: number;
        existingProjectsUnchanged: number;
        unityInstallationsConfirmed: number;
        repositoriesConfirmed: number;
        localPackagesConfirmed: number;
        settingsChanged: boolean;
        themeChanged: boolean;
    };
}
