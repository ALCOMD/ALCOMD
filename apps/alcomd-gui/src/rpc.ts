import type { BackupCreateDefaultsParams, BackupCreateDefaultsResult, BackupCreateParams, BackupRestoreDefaultsParams, BackupRestoreDefaultsResult, BackupRestoreParams } from "@alcomd/sdk";
import type { RepositoryListImportPackagesParams, RepositoryListImportPackagesResult } from "@alcomd/sdk";
import type { ProjectSource, ProjectTarget } from "@alcomd/sdk";
import type { ProjectsCreateParams, ProjectsCreateResult, ProjectTemplatesExportParams, ProjectTemplatesExportResult, ProjectTemplatesListResult, ProjectTemplatesSaveParams, ProjectTemplatesSaveResult, ProjectTemplatesRemoveParams, ProjectTemplatesRemoveResult } from "@alcomd/sdk";
import type { LogsReadParams, LogsReadResult } from "@alcomd/sdk";
import type { NativeRpcMethods } from "@alcomd/sdk";
import type { ImportApplyParams, ImportApplyResult, ImportPreviewParams, ImportPreviewResult } from "@alcomd/sdk";
import type { ProjectInventoryParams, ProjectInventoryResult, ProjectRefreshAllParams, ProjectRefreshAllResult, ProjectTemplateEditParams, ProjectTemplateGetParams, ProjectTemplateGetResult } from "@alcomd/sdk";
import type { ProjectCandidateRequest, ProjectCandidatePage, ExtensionResult, RpcError } from "@alcomd/sdk";
import type { UnityHubOpenResult } from "@alcomd/sdk";
import type { RepositoryCredentials, RepositoryListCancelParams, RepositoryListCancelResult, RepositoryListExportResult, RepositoryListImportParams, RepositoryListImportPreview, RepositoryListImportPreviewParams, RepositoryListImportResult, RepositoryListInspection, RepositoryListPreview, RepositoryRefreshAllParams, RepositoryRefreshAllResult, RepositoryMoveParams, RepositoryMoveResult, RepositorySetDisplayNameParams } from "@alcomd/sdk";
import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { GuiEventsRequest, GuiEventMessage, GuiEventSubscription } from "./event-types";
import type { GuiUnityWindows, UnityWindowSnapshot } from "./unity-window-observation";
import type { ProjectListView } from "./core-models";
import { operationRequestOutcomeUnknown, writeRecoveryError } from "./request-errors";

import type { ExtensionOperationResult, ExtensionPlanResult, ExtensionsListResult, Operation, OperationAccepted, OperationWriteResult, OperationsListResult, PackageApplyPlanParams, PackageCursor, PackagePlan, PackagePlanBulkParams, PackagePlanDowngradeParams, PackagePlanInstallParams, PackagePlanRemoveParams, PackagePlanResolveParams, PackagePlanReinstallParams, ProjectUnityLaunchConfigMutationResult, ProjectUnityLaunchConfigResult, ProjectResult, ProjectsApplyCopyResult, ProjectsApplyDeleteDirectoryResult, ProjectsPlanCopyResult, ProjectsPlanDeleteDirectoryResult, ProjectsApplyUnityMigrationResult, ProjectsPlanUnityMigrationResult, ProjectUnregisterResult, ProjectWriteResult, ProjectsListResult, RegistryCursor, RepositoriesListResult, RepositoryCursor, RepositoryPackagesResult, RepositoryResult, RepositorySource, RepositoryUnregisterResult, RepositoryWriteResult, SettingsGetResult, SettingsUpdate, SystemStatus, UnityInstallationResult, UnityInstallationRemoveResult, UnityInstallationsListResult, UnityLaunchResult, UnityLaunchOptionsResult, UnityWriterState, UserPackageCursor, UserPackageUnregisterResult, UserPackageResult, UserPackagesListResult, UserPackageWriteResult } from "./core-models";

export type FileDrag = { type: "leave" } | { type: "hover"; x: number; y: number } | { type: "drop"; x: number; y: number; paths: string[] };
export type NativeFileKind = "backupZip" | "repositoryManifest" | "unityEditor" | "extensionPackage" | "templateAttachment" | "extensionFile";
type UnityMigrationMode = NativeRpcMethods["projects.applyUnityMigration"]["params"]["target"];

export interface GuiRpcClient {
    clientCatalogList(params: NativeRpcMethods["clients.catalog.list"]["params"]): Promise<NativeRpcMethods["clients.catalog.list"]["result"]>;
    readonly unityWindows?: GuiUnityWindows;
    subscribeEvents(request: GuiEventsRequest, receive: (message: GuiEventMessage) => void): Promise<GuiEventSubscription>;
    packageQueryProjectCandidates(params: ProjectCandidateRequest): Promise<ProjectCandidatePage>;
    systemStatus(): Promise<SystemStatus>;
    eventsList(afterSequence:number,limit?:number): Promise<{events:import("@alcomd/sdk").CoreEvent[]; nextSequence:number}>;
    stateCheck(idempotencyKey: string): Promise<OperationAccepted>;
    operationsList(cursor?: OperationsListResult["nextCursor"], activeOnly?: boolean): Promise<OperationsListResult>;
    logsRead(params: LogsReadParams): Promise<LogsReadResult>;
    operationGet(operationId: string, includeProgressItems?: boolean): Promise<Operation>;
    operationCancel(operationId: string, expectedRevision: number, idempotencyKey: string): Promise<OperationWriteResult>;
    settingsGet(): Promise<SettingsGetResult>;
    settingsUpdate(expectedRevision: number, update: SettingsUpdate): Promise<SettingsGetResult>;
    projectsList(cursor?: RegistryCursor, view?: ProjectListView, expectedViewSequence?: number): Promise<ProjectsListResult>;
    projectGet(projectId: string): Promise<ProjectResult>;
    projectInventory(params: ProjectInventoryParams): Promise<ProjectInventoryResult>;
    openProjectDirectory(projectId: string): Promise<void>;
    selectDirectory(currentPath?: string): Promise<string | undefined>;
    importPreview(params: ImportPreviewParams): Promise<ImportPreviewResult>;
    importApply(params: ImportApplyParams): Promise<ImportApplyResult>;
    selectFile(kind: NativeFileKind, currentPath?: string, extensions?: string[]): Promise<string | undefined>;
    subscribeFileDrag?(receive: (event: FileDrag) => void): Promise<() => void>;
    selectProjectTemplateFile(mode: "open" | "save", fileName?: string, currentPath?: string): Promise<string | undefined>;
    selectUnityHub(currentPath: string | null): Promise<string | undefined>;
    unityHubOpen(expectedRevision: number, expectedTargetToken: string | null): Promise<UnityHubOpenResult>;
    openUnityHubDownload(): Promise<void>;
    projectRegister(source: ProjectSource, idempotencyKey: string): Promise<ProjectWriteResult>;
    projectsRefreshAll(idempotencyKey: string): Promise<ProjectRefreshAllResult>;
    projectInitializeVpm(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectWriteResult>;
    projectSetFavorite(projectId: string, favorite: boolean, expectedRevision: number, idempotencyKey: string): Promise<ProjectWriteResult>;
    projectUnregister(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectUnregisterResult>;
    projectPlanCopy(sourceProjectId: string, expectedRevision: number, target: ProjectTarget, idempotencyKey: string): Promise<ProjectsPlanCopyResult>;
    projectApplyCopy(planId: string, expectedRevision: number, progress?: "inline"): Promise<ProjectsApplyCopyResult>;
    projectPlanDeleteDirectory(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectsPlanDeleteDirectoryResult>;
    projectApplyDeleteDirectory(planId: string, expectedRevision: number): Promise<ProjectsApplyDeleteDirectoryResult>;
    repositoriesInspect(source: RepositorySource, credentials?: RepositoryCredentials): Promise<RepositoryResult & {previewId?:string}>;
    selectRepositoryListFile(mode: "open" | "save", currentPath?: string): Promise<string | undefined>;
    repositoryListImportInspect(path: string): Promise<RepositoryListInspection>;
    repositoryListImportPreview(params: RepositoryListImportPreviewParams): Promise<RepositoryListImportPreview>;
    repositoryListImportListPackages(params: RepositoryListImportPackagesParams): Promise<RepositoryListImportPackagesResult>;
    repositoryListImportApply(params: RepositoryListImportParams): Promise<RepositoryListImportResult>;
    repositoryListImportCancel(idempotencyKey: string): Promise<RepositoryListCancelResult>;
    openExportDirectory(path: string): Promise<void>;
    repositoryListPreviewExport(includeIntrinsic?: boolean, repositoryIds?: string[]): Promise<RepositoryListPreview>;
    repositoryListExportFile(destinationFile: string, expectedFingerprint: string, confirm: boolean, includeIntrinsic?: boolean, repositoryIds?: string[]): Promise<RepositoryListExportResult>;
    repositoriesList(cursor?: RepositoryCursor): Promise<RepositoriesListResult>;
    repositoryGet(repositoryId: string): Promise<RepositoryResult>;
    repositoryPackages(repositoryId: string, cursor?: PackageCursor): Promise<RepositoryPackagesResult>;
    openPackageLink(url: string): Promise<void>;
    repositoryRegister(previewId: string, idempotencyKey: string): Promise<RepositoryWriteResult>;
    repositorySetCredentials(repositoryId: string, expectedRevision: number, credentials: RepositoryCredentials | null, idempotencyKey: string): Promise<RepositoryWriteResult>;
    repositoryMove(repositoryId: string, beforeRepositoryId: string | null, expectedOrderFingerprint: string, idempotencyKey: string): Promise<RepositoryMoveResult>;
    repositorySetDisplayName(repositoryId: string, expectedRevision: number, displayName: string | null, idempotencyKey: string): Promise<RepositoryWriteResult>;
    repositoryRefresh(repositoryId: string, expectedRevision: number, idempotencyKey: string): Promise<RepositoryWriteResult>;
    repositoriesRefreshAll(idempotencyKey: string): Promise<RepositoryRefreshAllResult>;
    repositoryUnregister(repositoryId: string, expectedRevision: number, idempotencyKey: string): Promise<RepositoryUnregisterResult>;
    packagePlanInstall(params: PackagePlanInstallParams): Promise<PackagePlan>;
    packagePlanRemove(params: PackagePlanRemoveParams): Promise<PackagePlan>;
    packagePlanUpgrade(params: PackagePlanInstallParams): Promise<PackagePlan>;
    packagePlanDowngrade(params: PackagePlanDowngradeParams): Promise<PackagePlan>;
    packagePlanResolve(params: PackagePlanResolveParams): Promise<PackagePlan>;
    packagePlanReinstall(params: PackagePlanReinstallParams): Promise<PackagePlan>;
    packagePlanBulk(params: PackagePlanBulkParams): Promise<PackagePlan>;
    packageApplyPlan(params: PackageApplyPlanParams): Promise<{ operationId: string; replayed: boolean }>;
    userPackagesList(cursor?: UserPackageCursor): Promise<UserPackagesListResult>;
    userPackageGet(userPackageId: string): Promise<UserPackageResult>;
    userPackageRegister(sourcePath: string, idempotencyKey: string): Promise<UserPackageWriteResult>;
    userPackageRefresh(userPackageId: string, expectedRevision: number, idempotencyKey: string): Promise<UserPackageWriteResult>;
    userPackageUnregister(userPackageId: string, expectedRevision: number, idempotencyKey: string): Promise<UserPackageUnregisterResult>;
    unityInstallationsList(cursor?: string, includeVersionOptions?: boolean): Promise<UnityInstallationsListResult>;
    unityInstallationGet(installationId: string): Promise<UnityInstallationResult>;
    unityInstallationRegister(executablePath: string, idempotencyKey: string): Promise<UnityInstallationResult>;
    unityInstallationRemove(installationId: string, expectedRevision: number, idempotencyKey: string): Promise<UnityInstallationRemoveResult>;
    unityInstallationsRefresh(idempotencyKey: string): Promise<UnityInstallationsListResult>;
    unityProjectLaunchConfigGet(projectId: string): Promise<ProjectUnityLaunchConfigResult>;
    unityProjectLaunchConfigSet(projectId: string, arguments_: string[], expectedRevision: number, idempotencyKey: string): Promise<ProjectUnityLaunchConfigMutationResult>;
    unityProjectLaunchConfigClear(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectUnityLaunchConfigMutationResult>;
    unityWriterState(projectId: string): Promise<UnityWriterState>;
    unityLaunchOptions(projectId: string, expectedProjectRevision: number, includeMigrationVersionOptions?: boolean): Promise<UnityLaunchOptionsResult>;
    unityLaunch(projectId: string, installationId: string, expectedProjectRevision: number, idempotencyKey: string): Promise<UnityLaunchResult>;
    projectPlanUnityMigration(projectId: string, targetInstallationId: string, expectedProjectRevision: number, idempotencyKey: string): Promise<ProjectsPlanUnityMigrationResult>;
    projectApplyUnityMigration(planId: string, idempotencyKey: string, progress?: "inline", mode?: UnityMigrationMode): Promise<ProjectsApplyUnityMigrationResult>;
    projectsCreate(params: ProjectsCreateParams): Promise<ProjectsCreateResult>;
    projectTemplatesList(cursor?: string): Promise<ProjectTemplatesListResult>;
    projectTemplateGet(params: ProjectTemplateGetParams): Promise<ProjectTemplateGetResult>;
    projectTemplateEdit(params: ProjectTemplateEditParams): Promise<ProjectTemplatesSaveResult>;
    projectTemplatesSave(params: ProjectTemplatesSaveParams): Promise<ProjectTemplatesSaveResult>;
    projectTemplatesExport(params: ProjectTemplatesExportParams): Promise<ProjectTemplatesExportResult>;
    projectTemplatesRemove(params: ProjectTemplatesRemoveParams): Promise<ProjectTemplatesRemoveResult>;
    backupCreate(params: BackupCreateParams): Promise<OperationAccepted>;
    backupCreateDefaults(params: BackupCreateDefaultsParams): Promise<BackupCreateDefaultsResult>;
    backupRestore(params: BackupRestoreParams): Promise<OperationAccepted>;
    backupRestoreDefaults(params: BackupRestoreDefaultsParams): Promise<BackupRestoreDefaultsResult>;
    extensionsList(cursor?: string): Promise<ExtensionsListResult>;
    extensionGet(extensionId: string): Promise<ExtensionResult>;
    extensionInspectSource(url: string): Promise<import("@alcomd/sdk").ExtensionSourcePreview>;
    extensionPlanInstallFromSource(url: string, version: string, expectedSourceFingerprint: string, options?: import("@alcomd/sdk").ExtensionSourceOptions): Promise<ExtensionPlanResult>;
    extensionPlanInstall(packagePath: string, expectedRevision: number, options?: import("@alcomd/sdk").ExtensionInstallOptions): Promise<ExtensionPlanResult>;
    extensionApplyInstall(planId: string, idempotencyKey: string): Promise<ExtensionOperationResult>;
    extensionEnable(extensionId: string, expectedRevision: number, options: import("@alcomd/sdk").ExtensionEnableOptions, idempotencyKey: string): Promise<ExtensionResult>;
    extensionDisable(extensionId: string, expectedRevision: number, idempotencyKey: string): Promise<ExtensionResult>;
    extensionPlanUninstall(extensionId: string, expectedRevision: number, dataDisposition: "retain_data" | "delete_data"): Promise<ExtensionPlanResult>;
    extensionApplyUninstall(planId: string, idempotencyKey: string): Promise<ExtensionOperationResult>;
    extensionInstall(params: NativeRpcMethods["extensions.install"]["params"]): Promise<NativeRpcMethods["extensions.install"]["result"]>;
    extensionUpdate(params: NativeRpcMethods["extensions.update"]["params"]): Promise<NativeRpcMethods["extensions.update"]["result"]>;
    extensionApplyUpdate(params: NativeRpcMethods["extensions.applyUpdate"]["params"]): Promise<NativeRpcMethods["extensions.applyUpdate"]["result"]>;
    extensionCheckUpdate(params: NativeRpcMethods["extensions.checkUpdate"]["params"]): Promise<NativeRpcMethods["extensions.checkUpdate"]["result"]>;
    extensionPagesClose(params: NativeRpcMethods["extensions.pages.close"]["params"]): Promise<NativeRpcMethods["extensions.pages.close"]["result"]>;
    extensionPagesDispatch(params: NativeRpcMethods["extensions.pages.dispatch"]["params"]): Promise<NativeRpcMethods["extensions.pages.dispatch"]["result"]>;
    extensionPagesOpen(params: NativeRpcMethods["extensions.pages.open"]["params"]): Promise<NativeRpcMethods["extensions.pages.open"]["result"]>;
    extensionPagesRefresh(params: NativeRpcMethods["extensions.pages.refresh"]["params"]): Promise<NativeRpcMethods["extensions.pages.refresh"]["result"]>;
    extensionPlanUpdate(params: NativeRpcMethods["extensions.planUpdate"]["params"]): Promise<NativeRpcMethods["extensions.planUpdate"]["result"]>;
}

class TauriGuiRpcClient implements GuiRpcClient {
    private interruptedWrites = new Map<string, { input: string; key: string }>();

    private async externalWrite<Result>(command: string, args: Record<string, unknown>, nested: boolean): Promise<Result> {
        const input = JSON.stringify(args);
        const interrupted = this.interruptedWrites.get(command);
        const recovering = interrupted?.input === input;
        const key = recovering ? interrupted.key : crypto.randomUUID();
        this.interruptedWrites.delete(command);
        const request = { ...args, idempotencyKey: key };
        try {
            return await invokeTyped<Result>(command, nested ? { params: request } : request);
        } catch (error: unknown) {
            const failure = writeRecoveryError(normalizeRpcError(error), recovering);
            if (operationRequestOutcomeUnknown(failure)) {
                this.interruptedWrites.set(command, { input, key });
            }
            throw failure;
        }
    }

    clientCatalogList(params: NativeRpcMethods["clients.catalog.list"]["params"]): Promise<NativeRpcMethods["clients.catalog.list"]["result"]> {
        return invokeTyped("gui_client_catalog_list", { params });
    }
    selectFile(kind: NativeFileKind, currentPath?: string, extensions?: string[]): Promise<string | undefined> {
        return invokeTyped<string | null>("gui_select_file", { kind, extensions: extensions ?? null, currentPath: currentPath ?? null }).then((path) => path ?? undefined);
    }

    subscribeFileDrag(receive: (event: FileDrag) => void): Promise<() => void> {
        return getCurrentWebview().onDragDropEvent(({ payload }) => {
            if (payload.type === "leave") { receive({ type: "leave" }); return; }
            // Native positions are physical pixels; DOM hit testing uses CSS pixels.
            const x = payload.position.x / window.devicePixelRatio;
            const y = payload.position.y / window.devicePixelRatio;
            receive(payload.type === "drop" ? { type: "drop", x, y, paths: payload.paths } : { type: "hover", x, y });
        });
    }

    readonly unityWindows: GuiUnityWindows = {
        start: (token, targets) => invokeTyped<UnityWindowSnapshot>("gui_unity_windows_start", { token, targets }),
        next: (token, after) => invokeTyped<UnityWindowSnapshot>("gui_unity_windows_next", { token, after }),
        stop: (token) => invokeTyped<void>("gui_unity_windows_stop", { token }),
        focus: (projectId, expectedRevision) => invokeTyped<void>("gui_focus_project_unity", { params: { projectId, expectedRevision, idempotencyKey: crypto.randomUUID() } })
    };

    async subscribeEvents(request: GuiEventsRequest, receive: (message: GuiEventMessage) => void): Promise<GuiEventSubscription> {
        const channel = new Channel<GuiEventMessage>();
        channel.onmessage = receive;
        await invokeTyped<void>("gui_events_start", { ...request, channel });
        return {
            acknowledge: (batch) => invokeTyped("gui_events_ack", { consumerId: request.consumerId, generation: request.generation,
                subscriptionId: batch.subscriptionId, batchId: batch.batchId }),
            close: () => invokeTyped("gui_events_cancel", { consumerId: request.consumerId, generation: request.generation })
        };
    }
    selectRepositoryListFile(mode: "open" | "save", currentPath?: string): Promise<string | undefined> {
        return invokeTyped<string | null>("gui_select_repository_list_file", { mode, currentPath: currentPath ?? null }).then((path) => path ?? undefined);
    }

    selectProjectTemplateFile(mode: "open" | "save", fileName?: string, currentPath?: string): Promise<string | undefined> {
        return invokeTyped<string | null>("gui_select_project_template_file", { mode, fileName, currentPath: currentPath ?? null }).then((path) => path ?? undefined);
    }
    repositoryListImportInspect(path: string): Promise<RepositoryListInspection> {
        return invokeTyped("gui_repository_list_import_inspect", { path });
    }

    repositoryListImportPreview(params: RepositoryListImportPreviewParams): Promise<RepositoryListImportPreview> {
        return invokeTyped("gui_repository_list_import_preview", { params });
    }
    repositoryListImportListPackages(params: RepositoryListImportPackagesParams): Promise<RepositoryListImportPackagesResult> {
        return invokeTyped("gui_repository_list_import_list_packages", { params });
    }

    repositoryListImportApply(params: RepositoryListImportParams): Promise<RepositoryListImportResult> {
        return invokeTyped("gui_repository_list_import_apply", { params });
    }
    repositoryListImportCancel(idempotencyKey: string): Promise<RepositoryListCancelResult> {
        const params: RepositoryListCancelParams = { idempotencyKey };
        return invokeTyped("gui_repository_list_import_cancel", { params });
    }
    openExportDirectory(path: string): Promise<void> {
        return invokeTyped("gui_open_export_directory", { path });
    }
    repositoryListPreviewExport(includeIntrinsic?: boolean, repositoryIds?: string[]): Promise<RepositoryListPreview> {
        return invokeTyped("gui_repository_list_preview_export", { includeIntrinsic, repositoryIds });
    }
    repositoryListExportFile(destinationFile: string, expectedFingerprint: string, confirm: boolean, includeIntrinsic?: boolean, repositoryIds?: string[]): Promise<RepositoryListExportResult> {
        return this.externalWrite("gui_repository_list_export_file", { destinationFile, expectedFingerprint, confirm, includeIntrinsic, repositoryIds }, false);
    }
    packageQueryProjectCandidates(params: ProjectCandidateRequest): Promise<ProjectCandidatePage> {
        return invokeTyped("gui_package_query_project_candidates", { params });
    }
    systemStatus(): Promise<SystemStatus> {
        return invokeTyped("gui_system_status", {});
    }

    eventsList(afterSequence:number,limit?:number): ReturnType<GuiRpcClient["eventsList"]> {
        return invoke("gui_events_list",{afterSequence,limit});
    }

    stateCheck(idempotencyKey: string): Promise<OperationAccepted> {
        return invokeTyped("gui_state_check", { idempotencyKey });
    }

    logsRead(params: LogsReadParams): Promise<LogsReadResult> {
        return invoke("gui_logs_read", { params });
    }

    operationsList(cursor?: OperationsListResult["nextCursor"], activeOnly = false): Promise<OperationsListResult> {
        return invokeTyped("gui_operations_list", { params: { cursor, limit: 100, activeOnly } });
    }

    operationGet(operationId: string, includeProgressItems = false): Promise<Operation> {
        return invokeTyped("gui_operation_get", { operationId, includeProgressItems });
    }

    operationCancel(operationId: string, expectedRevision: number, idempotencyKey: string): Promise<OperationWriteResult> {
        return invokeTyped("gui_operation_cancel", { operationId, expectedRevision, idempotencyKey });
    }

    settingsGet(): Promise<SettingsGetResult> {
        return invokeTyped("gui_settings_get", {});
    }

    settingsUpdate(expectedRevision: number, update: SettingsUpdate): Promise<SettingsGetResult> {
        return this.externalWrite("gui_settings_update", { expectedRevision, update }, true);
    }

    projectsList(cursor?: RegistryCursor, view?: ProjectListView, expectedViewSequence?: number): Promise<ProjectsListResult> {
        return invokeTyped("gui_projects_list", { params: { cursor, limit: 100, view, expectedViewSequence } });
    }

    projectGet(projectId: string): Promise<ProjectResult> {
        return invokeTyped("gui_project_get", { projectId });
    }

    openProjectDirectory(projectId: string): Promise<void> {
        return invokeTyped("gui_open_project_directory", { params: { projectId, idempotencyKey: crypto.randomUUID() } });
    }

    selectDirectory(currentPath?: string): Promise<string | undefined> {
        return invokeTyped<string | null>("gui_select_directory", { currentPath: currentPath ?? null }).then((path) => path ?? undefined);
    }

    importPreview(params: ImportPreviewParams): Promise<ImportPreviewResult> {
        return invokeTyped("gui_import_preview", { params });
    }

    importApply(params: ImportApplyParams): Promise<ImportApplyResult> {
        return invokeTyped("gui_import_apply", { params });
    }

    selectUnityHub(currentPath: string | null): Promise<string | undefined> {
        return invokeTyped<string | null>("gui_select_unity_hub", { currentPath }).then((path) => path ?? undefined);
    }

    unityHubOpen(expectedRevision: number, expectedTargetToken: string | null): Promise<UnityHubOpenResult> {
        return this.externalWrite("gui_unity_hub_open", { expectedRevision, expectedTargetToken }, true);
    }

    openUnityHubDownload(): Promise<void> {
        return invokeTyped("gui_open_unity_hub_download", { params: { idempotencyKey: crypto.randomUUID() } });
    }

    projectRegister(source: ProjectSource, idempotencyKey: string): Promise<ProjectWriteResult> {
        return invokeTyped("gui_project_register", { params: { source, idempotencyKey } });
    }

    projectsRefreshAll(idempotencyKey: string): Promise<ProjectRefreshAllResult> {
        const params: ProjectRefreshAllParams = { idempotencyKey };
        return invokeTyped("gui_projects_refresh_all", { params });
    }
    projectInitializeVpm(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectWriteResult> {
        return invokeTyped("gui_project_initialize_vpm", { params: { projectId, expectedRevision, idempotencyKey } });
    }

    projectSetFavorite(projectId: string, favorite: boolean, expectedRevision: number, idempotencyKey: string): Promise<ProjectWriteResult> {
        return invokeTyped("gui_project_set_favorite", { params: { projectId, favorite, expectedRevision, idempotencyKey } });
    }

    projectUnregister(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectUnregisterResult> {
        return invokeTyped("gui_project_unregister", { projectId, expectedRevision, idempotencyKey });
    }

    projectPlanCopy(sourceProjectId: string, expectedRevision: number, target: ProjectTarget, idempotencyKey: string): Promise<ProjectsPlanCopyResult> {
        return invokeTyped("gui_project_plan_copy", { params: { sourceProjectId, expectedRevision, target, idempotencyKey } });
    }

    projectApplyCopy(planId: string, expectedRevision: number): Promise<ProjectsApplyCopyResult> {
        return invokeTyped("gui_project_apply_copy", { params: { planId, expectedRevision, idempotencyKey: planId } });
    }

    projectPlanDeleteDirectory(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectsPlanDeleteDirectoryResult> {
        return invokeTyped("gui_project_plan_delete_directory", { params: { projectId, expectedRevision, idempotencyKey } });
    }

    projectApplyDeleteDirectory(planId: string, expectedRevision: number): Promise<ProjectsApplyDeleteDirectoryResult> {
        return invokeTyped("gui_project_apply_delete_directory", { params: { planId, expectedRevision, idempotencyKey: planId } });
    }

    repositoriesInspect(source: RepositorySource, credentials?: RepositoryCredentials): Promise<RepositoryResult & {previewId?:string}> {
        return invokeTyped("gui_repositories_inspect", { params: { source, credentials } });
    }

    repositoriesList(cursor?: RepositoryCursor): Promise<RepositoriesListResult> {
        return invokeTyped("gui_repositories_list", { params: { cursor, limit: 100 } });
    }

    repositoryGet(repositoryId: string): Promise<RepositoryResult> {
        return invokeTyped("gui_repository_get", { repositoryId });
    }

    repositoryPackages(repositoryId: string, cursor?: PackageCursor): Promise<RepositoryPackagesResult> {
        return invokeTyped("gui_repository_packages", { params: { repositoryId, cursor, limit: 100 } });
    }

    openPackageLink(url: string): Promise<void> {
        return invokeTyped("gui_open_package_link", { url });
    }

    repositoryRegister(previewId: string, idempotencyKey: string): Promise<RepositoryWriteResult> {
        return invokeTyped("gui_repository_register", { previewId, idempotencyKey });
    }

    repositorySetCredentials(repositoryId: string, expectedRevision: number, credentials: RepositoryCredentials | null, idempotencyKey: string): Promise<RepositoryWriteResult> {
        return invokeTyped("gui_repository_set_credentials", { params: { repositoryId, expectedRevision, credentials, idempotencyKey } });
    }

    repositoryMove(repositoryId: string, beforeRepositoryId: string | null, expectedOrderFingerprint: string, idempotencyKey: string): Promise<RepositoryMoveResult> {
        const params: RepositoryMoveParams = { repositoryId, beforeRepositoryId, expectedOrderFingerprint, idempotencyKey };
        return invokeTyped("gui_repository_move", { params });
    }

    repositorySetDisplayName(repositoryId: string, expectedRevision: number, displayName: string | null, idempotencyKey: string): Promise<RepositoryWriteResult> {
        const params: RepositorySetDisplayNameParams = { repositoryId, expectedRevision, displayName, idempotencyKey };
        return invokeTyped("gui_repository_set_display_name", { params });
    }

    repositoryRefresh(repositoryId: string, expectedRevision: number, idempotencyKey: string): Promise<RepositoryWriteResult> {
        return invokeTyped("gui_repository_refresh", { repositoryId, expectedRevision, idempotencyKey });
    }

    repositoriesRefreshAll(idempotencyKey: string): Promise<RepositoryRefreshAllResult> {
        const params: RepositoryRefreshAllParams = { idempotencyKey };
        return invokeTyped("gui_repositories_refresh_all", { params });
    }

    repositoryUnregister(repositoryId: string, expectedRevision: number, idempotencyKey: string): Promise<RepositoryUnregisterResult> {
        return invokeTyped("gui_repository_unregister", { repositoryId, expectedRevision, idempotencyKey });
    }

    packagePlanInstall(params: PackagePlanInstallParams): Promise<PackagePlan> {
        return invokeTyped("gui_package_plan_install", { params });
    }

    packagePlanRemove(params: PackagePlanRemoveParams): Promise<PackagePlan> {
        return invokeTyped("gui_package_plan_remove", { params });
    }

    packagePlanUpgrade(params: PackagePlanInstallParams): Promise<PackagePlan> {
        return invokeTyped("gui_package_plan_upgrade", { params });
    }

    packagePlanDowngrade(params: PackagePlanDowngradeParams): Promise<PackagePlan> {
        return invokeTyped("gui_package_plan_downgrade", { params });
    }

    packagePlanResolve(params: PackagePlanResolveParams): Promise<PackagePlan> {
        return invokeTyped("gui_package_plan_resolve", { params });
    }

    packagePlanReinstall(params: PackagePlanReinstallParams): Promise<PackagePlan> {
        return invokeTyped("gui_package_plan_reinstall", { params });
    }

    packagePlanBulk(params: PackagePlanBulkParams): Promise<PackagePlan> {
        return invokeTyped("gui_package_plan_bulk", { params });
    }

    packageApplyPlan(params: PackageApplyPlanParams): Promise<{ operationId: string; replayed: boolean }> {
        return invokeTyped("gui_package_apply_plan", { params });
    }

    userPackagesList(cursor?: UserPackageCursor): Promise<UserPackagesListResult> {
        return invokeTyped("gui_user_packages_list", { params: { cursor, limit: 100 } });
    }

    userPackageGet(userPackageId: string): Promise<UserPackageResult> {
        return invokeTyped("gui_user_package_get", { userPackageId });
    }

    userPackageRegister(sourcePath: string, idempotencyKey: string): Promise<UserPackageWriteResult> {
        return invokeTyped("gui_user_package_register", { sourcePath, idempotencyKey });
    }

    userPackageRefresh(userPackageId: string, expectedRevision: number, idempotencyKey: string): Promise<UserPackageWriteResult> {
        return invokeTyped("gui_user_package_refresh", { userPackageId, expectedRevision, idempotencyKey });
    }

    userPackageUnregister(userPackageId: string, expectedRevision: number, idempotencyKey: string): Promise<UserPackageUnregisterResult> {
        return invokeTyped("gui_user_package_unregister", { userPackageId, expectedRevision, idempotencyKey });
    }

    unityInstallationsList(cursor?: string, includeVersionOptions?: boolean): Promise<UnityInstallationsListResult> {
        return invokeTyped("gui_unity_installations_list", { params: { cursor, limit: 100, includeVersionOptions } });
    }

    unityInstallationGet(installationId: string): Promise<UnityInstallationResult> {
        return invokeTyped("gui_unity_installation_get", { installationId });
    }

    unityInstallationRegister(executablePath: string, idempotencyKey: string): Promise<UnityInstallationResult> {
        return invokeTyped("gui_unity_installation_register", { executablePath, idempotencyKey });
    }

    unityInstallationRemove(installationId: string, expectedRevision: number, idempotencyKey: string): Promise<UnityInstallationRemoveResult> {
        return invokeTyped("gui_unity_installation_remove", { installationId, expectedRevision, idempotencyKey });
    }

    unityInstallationsRefresh(idempotencyKey: string): Promise<UnityInstallationsListResult> {
        return invokeTyped("gui_unity_installations_refresh", { idempotencyKey });
    }

    unityProjectLaunchConfigGet(projectId: string): Promise<ProjectUnityLaunchConfigResult> {
        return invokeTyped("gui_unity_project_launch_config_get", { projectId });
    }

    unityProjectLaunchConfigSet(projectId: string, arguments_: string[], expectedRevision: number, idempotencyKey: string): Promise<ProjectUnityLaunchConfigMutationResult> {
        return invokeTyped("gui_unity_project_launch_config_set", { params: { projectId, arguments: arguments_, expectedRevision, idempotencyKey } });
    }

    unityProjectLaunchConfigClear(projectId: string, expectedRevision: number, idempotencyKey: string): Promise<ProjectUnityLaunchConfigMutationResult> {
        return invokeTyped("gui_unity_project_launch_config_clear", { params: { projectId, expectedRevision, idempotencyKey } });
    }

    unityWriterState(projectId: string): Promise<UnityWriterState> {
        return invokeTyped("gui_unity_writer_state", { projectId });
    }

    async unityLaunchOptions(projectId: string, expectedProjectRevision: number, includeMigrationVersionOptions?: boolean): Promise<UnityLaunchOptionsResult> {
        const result = await invokeTyped<UnityLaunchOptionsResult>("gui_unity_launch_options", { params: { projectId, expectedProjectRevision, includeMigrationVersionOptions } });
        if (includeMigrationVersionOptions && result.migrationVersionOptions === undefined) throw new Error("Missing Unity migration version options");
        return result;
    }

    unityLaunch(projectId: string, installationId: string, expectedProjectRevision: number, idempotencyKey: string): Promise<UnityLaunchResult> {
        return invokeTyped("gui_unity_launch", { params: { projectId, installationId, expectedProjectRevision, idempotencyKey } });
    }

    projectPlanUnityMigration(projectId: string, targetInstallationId: string, expectedProjectRevision: number, idempotencyKey: string): Promise<ProjectsPlanUnityMigrationResult> {
        return invokeTyped("gui_project_plan_unity_migration", { params: { projectId, targetInstallationId, expectedProjectRevision, idempotencyKey } });
    }

    projectApplyUnityMigration(planId: string, idempotencyKey: string, _progress?: "inline", mode?: UnityMigrationMode): Promise<ProjectsApplyUnityMigrationResult> {
        return invokeTyped("gui_project_apply_unity_migration", { params: { planId, idempotencyKey, target: mode } });
    }

    projectsCreate(params: ProjectsCreateParams): Promise<ProjectsCreateResult> {
        return invokeTyped("gui_projects_create", { params });
    }

    projectTemplatesList(cursor?: string): Promise<ProjectTemplatesListResult> {
        return invokeTyped("gui_project_templates_list", { params: { limit: 100, cursor } });
    }

    projectInventory(params: ProjectInventoryParams): Promise<ProjectInventoryResult> {
        return invokeTyped("gui_project_inventory", { params });
    }

    projectTemplateGet(params: ProjectTemplateGetParams): Promise<ProjectTemplateGetResult> {
        return invokeTyped("gui_project_template_get", { params });
    }

    projectTemplateEdit(params: ProjectTemplateEditParams): Promise<ProjectTemplatesSaveResult> {
        return invokeTyped("gui_project_template_edit", { params });
    }

    projectTemplatesSave(params: ProjectTemplatesSaveParams): Promise<ProjectTemplatesSaveResult> {
        return invokeTyped("gui_project_templates_save", { params });
    }

    projectTemplatesExport(params: ProjectTemplatesExportParams): Promise<ProjectTemplatesExportResult> {
        return invokeTyped("gui_project_templates_export", { params });
    }

    projectTemplatesRemove(params: ProjectTemplatesRemoveParams): Promise<ProjectTemplatesRemoveResult> {
        return invokeTyped("gui_project_templates_remove", { params });
    }

    backupCreate(params: BackupCreateParams): Promise<OperationAccepted> {
        return invokeTyped("gui_backup_create", { params });
    }
    backupCreateDefaults(params: BackupCreateDefaultsParams): Promise<BackupCreateDefaultsResult> {
        return invokeTyped("gui_backup_create_defaults", { params });
    }

    backupRestore(params: BackupRestoreParams): Promise<OperationAccepted> {
        return invokeTyped("gui_backup_restore", { params });
    }
    backupRestoreDefaults(params: BackupRestoreDefaultsParams): Promise<BackupRestoreDefaultsResult> {
        return invokeTyped("gui_backup_restore_defaults", { params });
    }

    extensionsList(cursor?: string): Promise<ExtensionsListResult> {
        return invokeTyped("gui_extensions_list", { params: { limit: 100, ...(cursor === undefined ? {} : { cursor }) } });
    }

    extensionGet(extensionId: string): Promise<ExtensionResult> {
        return invokeTyped("gui_extension_get", { extensionId });
    }

    extensionInspectSource(url: string): Promise<import("@alcomd/sdk").ExtensionSourcePreview> {
        return invokeTyped("gui_extension_inspect_source", { params: { url } });
    }

    extensionPlanInstallFromSource(url: string, version: string, expectedSourceFingerprint: string, options?: import("@alcomd/sdk").ExtensionSourceOptions): Promise<ExtensionPlanResult> {
        return invokeTyped("gui_extension_plan_install_from_source", { params: { url, version, expectedSourceFingerprint, ...options } });
    }

    extensionPlanInstall(packagePath: string, expectedRevision: number, options?: import("@alcomd/sdk").ExtensionInstallOptions): Promise<ExtensionPlanResult> {
        return invokeTyped("gui_extension_plan_install", { params: { sourceKind: "local_owner_selected", packagePath, expectedRevision, ...options } });
    }

    extensionApplyInstall(planId: string, idempotencyKey: string): Promise<ExtensionOperationResult> {
        return invokeTyped("gui_extension_apply_install", { params: { planId, idempotencyKey } });
    }

    extensionEnable(extensionId: string, expectedRevision: number, options: import("@alcomd/sdk").ExtensionEnableOptions, idempotencyKey: string): Promise<ExtensionResult> {
        return invokeTyped("gui_extension_enable", { params: { extensionId, expectedRevision, ...options, idempotencyKey } });
    }

    extensionDisable(extensionId: string, expectedRevision: number, idempotencyKey: string): Promise<ExtensionResult> {
        return invokeTyped("gui_extension_disable", { params: { extensionId, expectedRevision, idempotencyKey } });
    }

    extensionPlanUninstall(extensionId: string, expectedRevision: number, dataDisposition: "retain_data" | "delete_data"): Promise<ExtensionPlanResult> {
        return invokeTyped("gui_extension_plan_uninstall", { params: { extensionId, expectedRevision, dataDisposition } });
    }

    extensionApplyUninstall(planId: string, idempotencyKey: string): Promise<ExtensionOperationResult> {
        return invokeTyped("gui_extension_apply_uninstall", { params: { planId, idempotencyKey } });
    }

    extensionInstall(params: NativeRpcMethods["extensions.install"]["params"]): Promise<NativeRpcMethods["extensions.install"]["result"]> {
        return invokeTyped("gui_extension_install", { params });
    }
    extensionUpdate(params: NativeRpcMethods["extensions.update"]["params"]): Promise<NativeRpcMethods["extensions.update"]["result"]> {
        return invokeTyped("gui_extension_update", { params });
    }
    extensionApplyUpdate(params: NativeRpcMethods["extensions.applyUpdate"]["params"]): Promise<NativeRpcMethods["extensions.applyUpdate"]["result"]> {
        return invokeTyped("gui_extension_apply_update", { params });
    }

    extensionCheckUpdate(params: NativeRpcMethods["extensions.checkUpdate"]["params"]): Promise<NativeRpcMethods["extensions.checkUpdate"]["result"]> {
        return invokeTyped("gui_extension_check_update", { params });
    }

    extensionPagesClose(params: NativeRpcMethods["extensions.pages.close"]["params"]): Promise<NativeRpcMethods["extensions.pages.close"]["result"]> {
        return invokeTyped("gui_extension_pages_close", { params });
    }

    extensionPagesDispatch(params: NativeRpcMethods["extensions.pages.dispatch"]["params"]): Promise<NativeRpcMethods["extensions.pages.dispatch"]["result"]> {
        return invokeTyped("gui_extension_pages_dispatch", { params });
    }

    extensionPagesOpen(params: NativeRpcMethods["extensions.pages.open"]["params"]): Promise<NativeRpcMethods["extensions.pages.open"]["result"]> {
        return invokeTyped("gui_extension_pages_open", { params });
    }

    extensionPagesRefresh(params: NativeRpcMethods["extensions.pages.refresh"]["params"]): Promise<NativeRpcMethods["extensions.pages.refresh"]["result"]> {
        return invokeTyped("gui_extension_pages_refresh", { params });
    }

    extensionPlanUpdate(params: NativeRpcMethods["extensions.planUpdate"]["params"]): Promise<NativeRpcMethods["extensions.planUpdate"]["result"]> {
        return invokeTyped("gui_extension_plan_update", { params });
    }
}

async function invokeTyped<Result>(command: string, args: Record<string, unknown>): Promise<Result> {
    try {
        return await invoke<Result>(command, args);
    } catch (error: unknown) {
        throw normalizeRpcError(error);
    }
}

export function normalizeRpcError(value: unknown): RpcError {
    if (isRecord(value) && typeof value.code === "string") {
        return {
            code: value.code,
            message: typeof value.message === "string"
                ? value.message
                : "The request could not be completed.",
            ...(typeof value.diagnosticId === "string"
                ? { diagnosticId: value.diagnosticId }
                : {})
        };
    }
    return {
        code: "daemon_unavailable",
        message: "The ALCOMD core is unavailable."
    };
}

function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === "object" && value !== null;
}

export const guiRpcClient: GuiRpcClient = new TauriGuiRpcClient();
