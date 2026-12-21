import type * as Observers from "./ai-observers.js";
import type * as Types from "./index.js";
import type {
    ClientCatalogDeclareParams, ClientCatalogDeclareResult, ClientCatalogListParams, ClientCatalogListResult,
    ClientConnectionsListParams, ClientConnectionsListResult
} from "./client-registry.js";

/** Execution semantics for supported native RPC methods. */
export const SDK_METHODS = {
    "backups.create": "write",
    "backups.createDefaults": "read",
    "backups.restore": "write",
    "backups.restoreDefaults": "read",
    "clients.catalog.declare": "write",
    "clients.catalog.list": "read",
    "clients.connections.list": "read",
    "desktop.focusProjectUnity": "write",
    "desktop.openProjectDirectory": "write",
    "desktop.openUnityHubDownload": "write",
    "events.list": "read",
    "events.subscribe": "stream",
    "extensions.applyInstall": "write",
    "extensions.applyUninstall": "write",
    "extensions.applyUpdate": "write",
    "extensions.checkUpdate": "read",
    "extensions.cliCommands.invoke": "write",
    "extensions.cliCommands.list": "read",
    "extensions.disable": "write",
    "extensions.enable": "write",
    "extensions.get": "read",
    "extensions.inspectSource": "read",
    "extensions.install": "write",
    "extensions.list": "read",
    "extensions.pages.close": "write",
    "extensions.pages.dispatch": "write",
    "extensions.pages.open": "write",
    "extensions.pages.refresh": "write",
    "extensions.planInstall": "write",
    "extensions.planInstallFromSource": "write",
    "extensions.planUninstall": "write",
    "extensions.planUpdate": "write",
    "extensions.update": "write",
    "import.apply": "write",
    "import.preview": "read",
    "logs.read": "read",
    "mcp.runtime.snapshot": "read",
    "mcp.transport.snapshot": "read",
    "operations.cancel": "write",
    "operations.get": "read",
    "operations.list": "read",
    "packages.applyPlan": "write",
    "packages.getProjectInventory": "read",
    "packages.planBulk": "write",
    "packages.planDowngrade": "write",
    "packages.planInstall": "write",
    "packages.planReinstall": "write",
    "packages.planRemove": "write",
    "packages.planResolve": "write",
    "packages.planUpgrade": "write",
    "packages.queryProjectCandidates": "read",
    "packages.userPackages.get": "read",
    "packages.userPackages.list": "read",
    "packages.userPackages.refresh": "write",
    "packages.userPackages.register": "write",
    "packages.userPackages.unregister": "write",
    "productUpdate.cancel": "write",
    "productUpdate.check": "write",
    "productUpdate.download": "write",
    "productUpdate.install": "write",
    "productUpdate.status": "read",
    "projectTemplates.edit": "write",
    "projectTemplates.export": "write",
    "projectTemplates.get": "read",
    "projectTemplates.list": "read",
    "projectTemplates.remove": "write",
    "projectTemplates.save": "write",
    "projects.applyCopy": "write",
    "projects.applyDeleteDirectory": "write",
    "projects.applyUnityMigration": "write",
    "projects.create": "write",
    "projects.get": "read",
    "projects.initializeVpm": "write",
    "projects.list": "read",
    "projects.planCopy": "write",
    "projects.planDeleteDirectory": "write",
    "projects.planUnityMigration": "write",
    "projects.refreshAll": "write",
    "projects.register": "write",
    "projects.setFavorite": "write",
    "projects.unregister": "write",
    "repositories.exportListFile": "write",
    "repositories.get": "read",
    "repositories.inspect": "read",
    "repositories.list": "read",
    "repositories.listImport.apply": "write",
    "repositories.listImport.cancel": "write",
    "repositories.listImport.inspect": "read",
    "repositories.listImport.listPackages": "read",
    "repositories.listImport.preview": "write",
    "repositories.listPackages": "read",
    "repositories.move": "write",
    "repositories.previewListExport": "read",
    "repositories.refresh": "write",
    "repositories.refreshAll": "write",
    "repositories.register": "write",
    "repositories.setCredentials": "write",
    "repositories.setDisplayName": "write",
    "repositories.unregister": "write",
    "settings.get": "read",
    "settings.update": "write",
    "state.check": "write",
    "system.status": "read",
    "unity.getLaunchOptions": "read",
    "unity.getWriterState": "read",
    "unity.hub.open": "write",
    "unity.installations.get": "read",
    "unity.installations.list": "read",
    "unity.installations.refresh": "write",
    "unity.installations.register": "write",
    "unity.installations.remove": "write",
    "unity.launch": "write",
    "unity.projectLaunchConfig.clear": "write",
    "unity.projectLaunchConfig.get": "read",
    "unity.projectLaunchConfig.set": "write",
    "unity.sessions.current": "read",
} as const;

export type BackupCreateParams = {
    projectId: string;
    expectedRevision: number;
    compressionMode?: Types.BackupCompressionMode;
    excludeVpmPackages?: boolean;
    includeLibrary?: boolean;
    destinationFile?: string;
    idempotencyKey: string;
};
export type BackupCreateDefaultsParams = { projectId: string };
export type BackupCreateDefaultsResult = {
    backupDirectory: string;
    fileName: string;
    options: Types.SettingsGetResult["settings"]["backups"];
};
export type BackupRestoreParams = {
    archivePath: string;
    projectName?: string;
    destinationDirectory?: string;
    idempotencyKey: string;
};
export type BackupRestoreDefaultsParams = { archivePath: string };
export type BackupRestoreDefaultsResult = { parentDirectory: string; projectName: string };
export type EmptyParams = Record<string, never>;
export type EventsListParams = { afterSequence: number; limit?: number };
export type EventsListResult = { events: Types.CoreEvent[]; nextSequence: number };
export type ExtensionApplyParams = { planId: string; idempotencyKey: string };
export type ExtensionEnableParams = ExtensionLifecycleParams & Types.ExtensionEnableOptions;
export type ExtensionCliCommandsListParams = { extensionId?: string; cursor?: string; limit?: number };
export type ExtensionCliCommandsInvokeParams = { extensionId: string; name: string; arguments: Record<string, unknown>; catalogFingerprint?: string };
export type ExtensionCliCommandsListResult = { commands: (Types.ExtensionEntry & { effect: "pure" | "read" | "plan" | "apply" | "cancel"; origin: { extensionId: string; packageDigest: string; version: string } })[]; nextCursor: string | null; catalogFingerprint: string };
export type ExtensionMcpToolsCallResult = { data: unknown; executionId: string; operationIds: string[]; replayed: boolean; error: string | null };
export type ExtensionIdParams = { extensionId: string };
export type ExtensionInspectSourceParams = { url: string };
type ExtensionPackageInput = { idempotencyKey: string; dataChoice?: "reuse" | "fresh" } & (
    { packagePath: string; url?: never; version?: never; expectedSourceFingerprint?: never }
    | { packagePath?: never; url: string; version: string; expectedSourceFingerprint?: string }
);
export type ExtensionInstallParams = ExtensionPackageInput & { enable?: boolean };
export type ExtensionUpdateParams = ExtensionPackageInput & { extensionId: string; expectedRevision?: number };
export type ExtensionInstallApplyParams = { planId: string; idempotencyKey: string };
export type ExtensionLifecycleParams = { extensionId: string; expectedRevision: number; idempotencyKey: string };
export type ExtensionPlanInstallFromSourceParams = Types.ExtensionSourceOptions & { url: string; version: string; expectedSourceFingerprint: string };
export type ExtensionPlanInstallParams = Types.ExtensionInstallOptions & { sourceKind: "local_owner_selected"; packagePath: string; expectedRevision: number };
export type ExtensionPlanUninstallParams = { extensionId: string; expectedRevision: number; dataDisposition: "retain_data" | "delete_data" };
export type ExtensionsListParams = { cursor?: string; limit?: number };
export type OperationsCancelParams = { operationId: string; expectedRevision: number; idempotencyKey: string };
export type OperationsGetParams = { operationId: string; includeProgressItems?: boolean };
export type PackageApplyPlanResult = Types.OperationAccepted;
export type PackagePlanUpgradeParams = Types.PackagePlanInstallParams;
export type ProjectIdParams = { projectId: string };
export type ProjectMutationParams = { projectId: string; expectedRevision: number; idempotencyKey: string };
export type ProjectRegisterParams = { source: Types.ProjectSource; idempotencyKey: string };
export type ProjectSetFavoriteParams = { projectId: string; favorite: boolean; expectedRevision: number; idempotencyKey: string };
export type ProjectUnityLaunchConfigClearParams = { projectId: string; expectedRevision: number; idempotencyKey: string };
export type ProjectUnityLaunchConfigSetParams = { projectId: string; arguments: string[]; expectedRevision: number; idempotencyKey: string };
export type ProjectsApplyCopyParams = { planId: string; expectedRevision?: number; idempotencyKey: string };
export type ProjectsApplyDeleteDirectoryParams = { planId: string; expectedRevision?: number; idempotencyKey: string };
export type UnityMigrationTarget = { kind: "inPlace"; operationId?: never } | { kind: "copy"; operationId: string };
export type ProjectsApplyUnityMigrationParams = { planId: string; idempotencyKey: string; target?: UnityMigrationTarget };
export type ProjectsListParams = { limit?: number } & (
    | { view?: never; cursor?: Types.RegistryCursor; expectedViewSequence?: never }
    | { view: Types.ProjectListView; cursor?: never; expectedViewSequence?: never }
    | { view: Types.ProjectListView; cursor: Types.RegistryCursor; expectedViewSequence: number }
);
export type ProjectsPlanCopyParams = { sourceProjectId: string; expectedRevision: number; target: Types.ProjectTarget; idempotencyKey: string };
export type ProjectsPlanDeleteDirectoryParams = { projectId: string; expectedRevision: number; idempotencyKey: string };
export type ProjectsPlanUnityMigrationParams = { projectId: string; targetInstallationId: string; expectedProjectRevision: number; idempotencyKey: string };
export type RegistryListParams = { cursor?: Types.RepositoryCursor; limit?: number };
export type RepositoryIdParams = { repositoryId: string };
export type RepositoryInspectParams = { source: Types.RepositorySource; credentials?: Types.RepositoryCredentials };
export type RepositoryListExportParams = { repositoryIds?: string[]; includeIntrinsic?: boolean; destinationFile: string; expectedFingerprint: string; idempotencyKey: string; confirm: boolean };
export type RepositoryListInspectParams = { path: string };
export type RepositoryListPreviewParams = { repositoryIds?: string[]; includeIntrinsic?: boolean };
export type RepositoryMutationParams = { repositoryId: string; expectedRevision: number; idempotencyKey: string };
export type RepositoryPackagesParams = { repositoryId: string; cursor?: Types.PackageCursor; limit?: number };
export type RepositoryRegisterParams = { previewId: string; idempotencyKey: string };
export type RepositorySetCredentialsParams = { repositoryId: string; expectedRevision: number; idempotencyKey: string; credentials: Types.RepositoryCredentials | null };
export type SettingsUpdateParams = { expectedRevision: number; update: Types.SettingsUpdate; idempotencyKey: string };
export type StateCheckParams = { idempotencyKey: string };
export type SystemStatusResult = Types.SystemStatus;
export type UnityInstallationIdParams = { installationId: string };
export type UnityInstallationRefreshParams = { idempotencyKey: string };
export type UnityInstallationRegisterParams = { executablePath: string; idempotencyKey: string };
export type UnityInstallationRemoveParams = { installationId: string; expectedRevision: number; idempotencyKey: string };
export type UnityInstallationsListParams = { cursor?: string; limit?: number; includeVersionOptions?: boolean };
export type UnityLaunchOptionsParams = { projectId: string; expectedProjectRevision: number; includeMigrationVersionOptions?: boolean };
export type UnityLaunchParams = { projectId: string; installationId: string; expectedProjectRevision: number; idempotencyKey: string };
export type UnityProjectIdParams = { projectId: string };
export type UserPackageRegisterParams = { sourcePath: string; idempotencyKey: string };
export type UserPackageGetParams = { userPackageId: string };
export type UserPackageMutationParams = { userPackageId: string; expectedRevision: number; idempotencyKey: string };
export type UserPackagesListParams = { cursor?: Types.UserPackageCursor; limit?: number };

type NativeProjectSnapshot = Omit<Types.ProjectSnapshot, "projectId" | "unityRevision" | "revision"> & {
    projectId: string | null;
    unityRevision: string | null;
    revision: number | null;
};
type NativeProjectResult = { project: NativeProjectSnapshot };
type NativeProjectWriteResult = NativeProjectResult & { replayed: boolean };
type NativeProjectsListResult = Omit<Types.ProjectsListResult, "projects"> & { projects: NativeProjectSnapshot[] };

type NativeRepositorySnapshot = Omit<Types.RepositorySnapshot, "repositoryId" | "declaredId" | "name" | "declaredUrl" | "revision"> & {
    repositoryId: string | null;
    declaredId: string | null;
    name: string | null;
    declaredUrl: string | null;
    revision: number | null;
};
type NativeRepositoryResult = { repository: NativeRepositorySnapshot };
type NativeRepositoryWriteResult = NativeRepositoryResult & { replayed: boolean };
type NativeRepositoriesListResult = Omit<Types.RepositoriesListResult, "repositories"> & { repositories: NativeRepositorySnapshot[] };

/** The wire DTOs accepted and returned by Core over native RPC v1. */
export interface NativeRpcMethods {
    "backups.create": { params: BackupCreateParams; result: Types.OperationAccepted };
    "backups.createDefaults": { params: BackupCreateDefaultsParams; result: BackupCreateDefaultsResult };
    "backups.restore": { params: BackupRestoreParams; result: Types.OperationAccepted };
    "backups.restoreDefaults": { params: BackupRestoreDefaultsParams; result: BackupRestoreDefaultsResult };
    "clients.catalog.declare": { params: ClientCatalogDeclareParams; result: ClientCatalogDeclareResult };
    "clients.catalog.list": { params: ClientCatalogListParams; result: ClientCatalogListResult };
    "clients.connections.list": { params: ClientConnectionsListParams; result: ClientConnectionsListResult };
    "desktop.focusProjectUnity": { params: { projectId: string; expectedRevision: number; idempotencyKey: string }; result: { outcome: "requested" } };
    "desktop.openProjectDirectory": { params: { projectId: string; idempotencyKey: string }; result: { outcome: "requested" } };
    "desktop.openUnityHubDownload": { params: { idempotencyKey: string }; result: { outcome: "requested" } };
    "events.list": { params: EventsListParams; result: EventsListResult };
    "events.subscribe": { params: Types.EventsSubscribeParams; result: Types.EventsSubscribeResult };
    "extensions.applyInstall": { params: ExtensionInstallApplyParams; result: Types.ExtensionOperationResult };
    "extensions.applyUninstall": { params: ExtensionApplyParams; result: Types.ExtensionOperationResult };
    "extensions.applyUpdate": { params: ExtensionInstallApplyParams; result: Types.ExtensionOperationResult };
    "extensions.checkUpdate": { params: ExtensionIdParams; result: Types.ExtensionSourcePreview };
    "extensions.cliCommands.invoke": { params: ExtensionCliCommandsInvokeParams; result: ExtensionMcpToolsCallResult };
    "extensions.cliCommands.list": { params: ExtensionCliCommandsListParams; result: ExtensionCliCommandsListResult };
    "extensions.disable": { params: ExtensionLifecycleParams; result: Types.ExtensionResult };
    "extensions.enable": { params: ExtensionEnableParams; result: Types.ExtensionResult };
    "extensions.get": { params: ExtensionIdParams; result: Types.ExtensionResult };
    "extensions.inspectSource": { params: ExtensionInspectSourceParams; result: Types.ExtensionSourcePreview };
    "extensions.install": { params: ExtensionInstallParams; result: Types.ExtensionOperationResult };
    "extensions.list": { params: ExtensionsListParams; result: Types.ExtensionsListResult };
    "extensions.pages.close": { params: Types.ExtensionPagesCloseParams; result: Types.ExtensionPagesCloseResult };
    "extensions.pages.dispatch": { params: Types.ExtensionPagesDispatchParams; result: Types.ExtensionPageResult };
    "extensions.pages.open": { params: Types.ExtensionPagesOpenParams; result: Types.ExtensionPageResult };
    "extensions.pages.refresh": { params: Types.ExtensionPagesRefreshParams; result: Types.ExtensionPageResult };
    "extensions.planInstall": { params: ExtensionPlanInstallParams; result: Types.ExtensionPlanResult };
    "extensions.planInstallFromSource": { params: ExtensionPlanInstallFromSourceParams; result: Types.ExtensionPlanResult };
    "extensions.planUninstall": { params: ExtensionPlanUninstallParams; result: Types.ExtensionPlanResult };
    "extensions.planUpdate": { params: Types.ExtensionPlanUpdateParams; result: Types.ExtensionPlanResult };
    "extensions.update": { params: ExtensionUpdateParams; result: Types.ExtensionOperationResult };
    "import.apply": { params: Types.ImportApplyParams; result: Types.ImportApplyResult };
    "import.preview": { params: Types.ImportPreviewParams; result: Types.ImportPreviewResult };
    "logs.read": { params: Types.LogsReadParams; result: Types.LogsReadResult };
    "mcp.runtime.snapshot": { params: Observers.RuntimeParams; result: Observers.RuntimeSnapshot };
    "mcp.transport.snapshot": { params: Observers.TransportQuery; result: Observers.TransportSnapshot };
    "operations.cancel": { params: OperationsCancelParams; result: Types.OperationWriteResult };
    "operations.get": { params: OperationsGetParams; result: Types.Operation };
    "operations.list": { params: Types.OperationsListParams; result: Types.OperationsListResult };
    "packages.applyPlan": { params: Types.PackageApplyPlanParams; result: PackageApplyPlanResult };
    "packages.getProjectInventory": { params: Types.ProjectInventoryParams; result: Types.ProjectInventoryResult };
    "packages.planBulk": { params: Types.PackagePlanBulkParams; result: Types.PackagePlan };
    "packages.planDowngrade": { params: Types.PackagePlanDowngradeParams; result: Types.PackagePlan };
    "packages.planInstall": { params: Types.PackagePlanInstallParams; result: Types.PackagePlan };
    "packages.planReinstall": { params: Types.PackagePlanReinstallParams; result: Types.PackagePlan };
    "packages.planRemove": { params: Types.PackagePlanRemoveParams; result: Types.PackagePlan };
    "packages.planResolve": { params: Types.PackagePlanResolveParams; result: Types.PackagePlan };
    "packages.planUpgrade": { params: PackagePlanUpgradeParams; result: Types.PackagePlan };
    "packages.queryProjectCandidates": { params: Types.ProjectCandidateRequest; result: Types.ProjectCandidatePage };
    "packages.userPackages.get": { params: UserPackageGetParams; result: Types.UserPackageResult };
    "packages.userPackages.list": { params: UserPackagesListParams; result: Types.UserPackagesListResult };
    "packages.userPackages.refresh": { params: UserPackageMutationParams; result: Types.UserPackageWriteResult };
    "packages.userPackages.register": { params: UserPackageRegisterParams; result: Types.UserPackageWriteResult };
    "packages.userPackages.unregister": { params: UserPackageMutationParams; result: Types.UserPackageUnregisterResult };
    "productUpdate.cancel": { params: EmptyParams; result: Types.ProductUpdateStatus };
    "productUpdate.check": { params: EmptyParams; result: Types.ProductUpdateStatus };
    "productUpdate.download": { params: Types.ProductUpdateDownloadParams; result: Types.ProductUpdateStatus };
    "productUpdate.install": { params: Types.ProductUpdateInstallParams; result: Types.ProductUpdateStatus };
    "productUpdate.status": { params: EmptyParams; result: Types.ProductUpdateStatus };
    "projectTemplates.edit": { params: Types.ProjectTemplateEditParams; result: Types.ProjectTemplatesSaveResult };
    "projectTemplates.export": { params: Types.ProjectTemplatesExportParams; result: Types.ProjectTemplatesSaveResult };
    "projectTemplates.get": { params: Types.ProjectTemplateGetParams; result: Types.ProjectTemplateGetResult };
    "projectTemplates.list": { params: Types.ProjectTemplatesListParams; result: Types.ProjectTemplatesListResult };
    "projectTemplates.remove": { params: Types.ProjectTemplatesRemoveParams; result: Types.ProjectTemplatesRemoveResult };
    "projectTemplates.save": { params: Types.ProjectTemplatesSaveParams; result: Types.ProjectTemplatesSaveResult };
    "projects.applyCopy": { params: ProjectsApplyCopyParams; result: Types.ProjectsApplyCopyResult };
    "projects.applyDeleteDirectory": { params: ProjectsApplyDeleteDirectoryParams; result: Types.ProjectsApplyDeleteDirectoryResult };
    "projects.applyUnityMigration": { params: ProjectsApplyUnityMigrationParams; result: Types.ProjectsApplyUnityMigrationResult };
    "projects.create": { params: Types.ProjectsCreateParams; result: Types.ProjectsCreateResult };
    "projects.get": { params: ProjectIdParams; result: NativeProjectResult };
    "projects.initializeVpm": { params: ProjectMutationParams; result: NativeProjectWriteResult };
    "projects.list": { params: ProjectsListParams; result: NativeProjectsListResult };
    "projects.planCopy": { params: ProjectsPlanCopyParams; result: Types.ProjectsPlanCopyResult };
    "projects.planDeleteDirectory": { params: ProjectsPlanDeleteDirectoryParams; result: Types.ProjectsPlanDeleteDirectoryResult };
    "projects.planUnityMigration": { params: ProjectsPlanUnityMigrationParams; result: Types.ProjectsPlanUnityMigrationResult };
    "projects.refreshAll": { params: Types.ProjectRefreshAllParams; result: Types.ProjectRefreshAllResult };
    "projects.register": { params: ProjectRegisterParams; result: NativeProjectWriteResult };
    "projects.setFavorite": { params: ProjectSetFavoriteParams; result: NativeProjectWriteResult };
    "projects.unregister": { params: ProjectMutationParams; result: Types.ProjectUnregisterResult };
    "repositories.exportListFile": { params: RepositoryListExportParams; result: Types.RepositoryListExportResult };
    "repositories.get": { params: RepositoryIdParams; result: NativeRepositoryResult };
    "repositories.inspect": { params: RepositoryInspectParams; result: NativeRepositoryResult & { previewId?: string } };
    "repositories.list": { params: RegistryListParams; result: NativeRepositoriesListResult };
    "repositories.listImport.apply": { params: Types.RepositoryListImportParams; result: Types.RepositoryListImportResult };
    "repositories.listImport.cancel": { params: Types.RepositoryListCancelParams; result: Types.RepositoryListCancelResult };
    "repositories.listImport.inspect": { params: RepositoryListInspectParams; result: Types.RepositoryListInspection };
    "repositories.listImport.listPackages": { params: Types.RepositoryListImportPackagesParams; result: Types.RepositoryListImportPackagesResult };
    "repositories.listImport.preview": { params: Types.RepositoryListImportPreviewParams; result: Types.RepositoryListImportPreview };
    "repositories.listPackages": { params: RepositoryPackagesParams; result: Types.RepositoryPackagesResult };
    "repositories.move": { params: Types.RepositoryMoveParams; result: Types.RepositoryMoveResult };
    "repositories.previewListExport": { params: RepositoryListPreviewParams; result: Types.RepositoryListPreview };
    "repositories.refresh": { params: RepositoryMutationParams; result: NativeRepositoryWriteResult };
    "repositories.refreshAll": { params: Types.RepositoryRefreshAllParams; result: Types.RepositoryRefreshAllResult };
    "repositories.register": { params: RepositoryRegisterParams; result: NativeRepositoryWriteResult };
    "repositories.setCredentials": { params: RepositorySetCredentialsParams; result: NativeRepositoryWriteResult };
    "repositories.setDisplayName": { params: Types.RepositorySetDisplayNameParams; result: NativeRepositoryWriteResult };
    "repositories.unregister": { params: RepositoryMutationParams; result: Types.RepositoryUnregisterResult };
    "settings.get": { params: EmptyParams; result: Types.SettingsGetResult };
    "settings.update": { params: SettingsUpdateParams; result: Types.SettingsGetResult };
    "state.check": { params: StateCheckParams; result: Types.OperationAccepted };
    "system.status": { params: EmptyParams; result: SystemStatusResult };
    "unity.getLaunchOptions": { params: UnityLaunchOptionsParams; result: Types.UnityLaunchOptionsResult };
    "unity.getWriterState": { params: UnityProjectIdParams; result: Types.UnityWriterState };
    "unity.hub.open": { params: Types.UnityHubOpenParams; result: Types.UnityHubOpenResult };
    "unity.installations.get": { params: UnityInstallationIdParams; result: Types.UnityInstallationResult };
    "unity.installations.list": { params: UnityInstallationsListParams; result: Types.UnityInstallationsListResult };
    "unity.installations.refresh": { params: UnityInstallationRefreshParams; result: Types.UnityInstallationsListResult };
    "unity.installations.register": { params: UnityInstallationRegisterParams; result: Types.UnityInstallationResult };
    "unity.installations.remove": { params: UnityInstallationRemoveParams; result: Types.UnityInstallationRemoveResult };
    "unity.launch": { params: UnityLaunchParams; result: Types.UnityLaunchResult };
    "unity.projectLaunchConfig.clear": { params: ProjectUnityLaunchConfigClearParams; result: Types.ProjectUnityLaunchConfigMutationResult };
    "unity.projectLaunchConfig.get": { params: UnityProjectIdParams; result: Types.ProjectUnityLaunchConfigResult };
    "unity.projectLaunchConfig.set": { params: ProjectUnityLaunchConfigSetParams; result: Types.ProjectUnityLaunchConfigMutationResult };
    "unity.sessions.current": { params: Types.UnitySessionsCurrentParams; result: Types.UnitySessionsCurrentResult };
}
