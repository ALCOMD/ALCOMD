import type { ExtensionRecord, PackageRemovalConflict, PackageSettings } from "./index.js";

export interface SystemStatus {
    product: string;
    daemonVersion: string;
    rpcVersion: number;
    state: string;
    capabilities: string[];
}

export interface OperationProgress {
    phase: string;
}

export interface Operation {
    operationId: string;
    kind: string;
    state: string;
    revision: number;
    createdAtMs: number;
    updatedAtMs: number;
    startedAtMs?: number;
    completedAtMs?: number;
    result?: unknown;
    errorCode?: string;
    diagnosticId?: string;
    progress?: OperationProgress;
}

export interface OperationAccepted { operationId: string; replayed: boolean }
export interface OperationWriteResult { operation: Operation; replayed: boolean }

export type AppearanceMode = "system" | "light" | "dark";
export type AppearanceMotion = "system" | "full" | "reduced";
export type AppearanceThemeScheme = "tonal-spot" | "fidelity" | "monochrome" | "neutral"
    | "vibrant" | "expressive" | "content" | "rainbow" | "fruit-salad";
export type SettingsLocale = "system" | "en-US" | "zh-CN" | "ja-JP";
export type BackupCompressionMode = "store" | "fast" | "level3" | "level5" | "level7" | "maximum";

export interface UnityHubLocation {
    status: "available" | "not_found" | "unavailable";
    source: "configured" | "discovered" | "none";
    path: string | null;
    targetToken: string | null;
    configuredPathStatus: "unset" | "available" | "invalid" | "unavailable";
}

export type NetworkProxy = { mode: "system" } | { mode: "direct" } | { mode: "custom"; url: string };

export interface IntegrationSettings { handleVccLinks: boolean; handleAlcomdLinks?: boolean; handleAlcomLinks?: boolean; handleRepositoryLists?: boolean; handleTemplates?: boolean; handleExtensionPackages?: boolean; handleAlcomRepositoryLists?: boolean; handleAlcomTemplates?: boolean; }

export type UpdateSource = "officialOnly" | "preferOfficial" | "preferMirror";

export interface OfficialSettings {
    updateSource?: UpdateSource;
    projects: { autoDiscover: boolean };
    backups: { compressionMode: BackupCompressionMode; includeVpmPackages: boolean; includeLibrary: boolean };
    paths: { projectDirectory: string | null; backupDirectory: string | null };
    unity: { hubPath: string | null; defaultLaunchArguments: string[] | null };
    window: { rememberState: boolean; fullscreen: boolean };
    integrations: IntegrationSettings;
    network: { proxy: NetworkProxy };
    appearance: {
        mode: AppearanceMode;
        sourceColor: string | null;
        scheme: AppearanceThemeScheme;
        motion: AppearanceMotion;
    };
    locale: SettingsLocale;
    packages: PackageSettings;
}

export interface SettingsGetResult {
    directories: { projectDirectory: string; backupDirectory: string };
    unityHub: UnityHubLocation;
    configSchema: 1;
    revision: number;
    settings: OfficialSettings;
}

export interface SettingsUpdate {
    updateSource?: UpdateSource;
    projects?: { autoDiscover: boolean };
    backups?: { compressionMode?: BackupCompressionMode; includeVpmPackages?: boolean; includeLibrary?: boolean };
    paths?: { projectDirectory?: string | null; backupDirectory?: string | null };
    unity?: { hubPath?: string | null; defaultLaunchArguments?: string[] | null };
    window?: { rememberState?: boolean; fullscreen?: boolean };
    integrations?: Partial<IntegrationSettings>;
    network?: OfficialSettings["network"];
    appearance?: {
        mode?: AppearanceMode;
        sourceColor?: string | null;
        scheme?: AppearanceThemeScheme;
        motion?: AppearanceMotion;
    };
    locale?: SettingsLocale;
    packages?: Partial<PackageSettings>;
}


export interface DependencyIdentity {
    packageId: string;
    value: string;
}

export interface ReadIssue {
    code: string;
    component: string;
    item: string;
    line?: number;
    column?: number;
}

export interface ProjectSnapshot {
    displayName?: string;
    projectId?: string;
    registeredAtMs?: number;
    favorite?: boolean;
    rootPath: string;
    directoryState?: "available" | "missing" | "unavailable";
    projectType: string;
    unityVersion: string;
    unityRevision?: string;
    vpmManifest: string;
    upmManifest: string;
    directDependencies: DependencyIdentity[];
    lockedDependencies: DependencyIdentity[];
    issues: ReadIssue[];
    lastModifiedAtMs?: number;
    revision?: number;
    /** Use for project package candidates, plans and apply. */
    contentRevision?: number;
}

export interface ProjectResult { project: ProjectSnapshot }
export type ProjectListSort = "name" | "type" | "unity" | "added" | "modified";
export interface ProjectListView { search?: string; sort: ProjectListSort; descending: boolean }
export interface ProjectsListResult { projects: ProjectSnapshot[]; nextCursor?: RegistryCursor; viewSequence?: number }
export interface ProjectWriteResult { project: ProjectSnapshot; replayed: boolean }
export interface ProjectRefreshAllParams { idempotencyKey: string }
export interface ProjectRefreshAllFailure { projectId: string; code: string }
export interface ProjectRefreshAllResult {
    updated: number;
    unchanged: number;
    failed: number;
    failures: ProjectRefreshAllFailure[];
    registered: number;
    discoveryIncomplete: boolean;
    replayed: boolean;
}
export interface ProjectUnregisterResult { projectId: string; revision: number; unregistered: boolean; replayed: boolean }

export interface ProjectCopyPlan {
    planId: string;
    sourceProjectId: string;
    sourceProjectRevision: number;
    sourceCanonicalRootPath: string;
    targetParentCanonicalPath: string;
    normalizedTargetLeaf: string;
    targetProjectId: string;
    writerEvidence: { state: string; observedAtMs: number };
    profile: {
        id: string;
        version: number;
        excludes: string[];
        quota: {
            maxEntries: number;
            maxSingleFileBytes: number;
            maxTotalRegularFileBytes: number;
            maxDepth: number;
            maxNormalizedPathUtf8Bytes: number;
        };
    };
    createdAtMs: number;
    expiresAtMs: number;
}

export interface ProjectsPlanCopyResult { plan: ProjectCopyPlan; replayed: boolean }
export interface ProjectsApplyCopyResult { operationId: string; targetProjectId: string; replayed: boolean }

export interface ProjectDeletePlan {
    planId: string;
    projectId: string;
    projectRevision: number;
    canonicalRootPath: string;
    normalizedLeaf: string;
    writerEvidence: { state: string; observedAtMs: number; safeEvidence: string[] };
    profile: { id: string; version: number; mode: string; protectedRootProfileVersion: number; progress: string };
    createdAtMs: number;
    expiresAtMs: number;
}

export interface ProjectsPlanDeleteDirectoryResult { plan: ProjectDeletePlan; replayed: boolean }
export interface ProjectsApplyDeleteDirectoryResult { operationId: string; projectId: string; replayed: boolean }

export interface RegistryCursor {
    registeredAtMs: number;
    id: string;
}

export type RepositorySource =
    | { kind: "local"; path: string }
    | { kind: "remote"; url: string };

export type ResourceProvider = { kind: "core" } | { kind: "extension"; extensionId: string };
export type ResourceOrigin = { kind: "userAdded" } | { kind: "intrinsic"; provider: ResourceProvider };

export interface RepositoryLocalization {
    name?: string;
    description?: string;
}

export interface PackageLocalization {
    displayName?: string;
    description?: string;
}

export interface RepositorySnapshot {
    credentialsConfigured?: boolean;
    origin: ResourceOrigin;
    actions?: { canRemove: boolean; canEditAuthentication: boolean };
    repositoryId?: string;
    source: RepositorySource;
    declaredId?: string;
    name?: string;
    displayName?: string;
    description?: string;
    localizations?: Record<string, RepositoryLocalization>;
    declaredUrl?: string;
    issues: ReadIssue[];
    revision?: number;
    refreshedAtMs: number;
}

export interface RepositoryResult { repository: RepositorySnapshot }
export interface RepositoryCursor extends RegistryCursor { orderFingerprint: string }
export interface RepositoriesListResult { repositories: RepositorySnapshot[]; nextCursor?: RepositoryCursor; orderFingerprint: string }
export interface RepositoryMoveParams {
    repositoryId: string;
    beforeRepositoryId: string | null;
    expectedOrderFingerprint: string;
    idempotencyKey: string;
}
export interface RepositoryMoveResult { changed: boolean; replayed: boolean }
export interface RepositoryWriteResult { repository: RepositorySnapshot; replayed: boolean }
export interface RepositoryUnregisterResult { repositoryId: string; revision: number; unregistered: boolean; replayed: boolean }

export interface RepositoryPackageVersion {
    packageId: string;
    version: string;
    displayName?: string;
    description?: string;
    localizations?: Record<string, PackageLocalization>;
    yanked: boolean;
    unity?: string;
    prerelease?: boolean;
    links?: {
        documentation?: { url: string };
        changelog?: { url: string };
    };
}

export interface RepositoryPackagesResult {
    packages: RepositoryPackageVersion[];
    nextCursor?: PackageCursor;
}

export interface PackageCursor {
    packageId: string;
    version: string;
}

export interface RepositoryPackageSourcePin {
    kind: "repository";
    repositoryId: string;
    repositoryRevision: number;
    sourceIdentity: string;
    manifestFingerprint: string;
    packageId: string;
    version: string;
    artifactUrl: string;
    archiveSha256?: string;
}

export interface UserPackageSourcePin {
    kind: "user_package";
    userPackageId: string;
    sourceRevision: number;
    sourceIdentity: string;
    manifestFingerprint: string;
    packageId: string;
    version: string;
    archiveSha256: string;
}

export type PackageSourcePin = RepositoryPackageSourcePin | UserPackageSourcePin;
export type PackageSourceSelector =
    | { kind: "repository"; repositoryId: string }
    | { kind: "user_package"; userPackageId: string };

export interface PackageMutation {
    kind: "install" | "remove" | "replace";
    packageId: string;
    fromVersion: string | null;
    toVersion: string | null;
    source: PackageSourcePin | null;
}

export interface PackageChangeSet {
    removalConflicts?: PackageRemovalConflict[];
    unityCompatibilityOverrides?: { packageId: string; version: string }[];
    formatVersion: 1;
    legacyRemovals?: { path: string; kind: "file" | "directory"; packageId: string }[];
    mutations: PackageMutation[];
    dependencyEdges: Array<{ fromPackageId: string; toPackageId: string; range: string; direct: boolean }>;
    vpmManifestSha256: string;
}

export interface PackagePlan {
    planId: string;
    action: "install" | "remove" | "upgrade" | "downgrade" | "resolve" | "reinstall" | "bulk";
    state: "unapplied" | "applied";
    projectId: string;
    /** The project content revision frozen by this plan. */
    contentRevision: number;
    changeSetFingerprint: string;
    changeSet: PackageChangeSet;
}

export interface PackagePlanInstallParams {
    allowUnityIncompatible?: boolean;
    projectId: string;
    /** Use the registered project's contentRevision. */
    expectedContentRevision: number;
    packageId: string;
    versionRange?: string | null;
    repositoryId?: string | null;
    source?: PackageSourceSelector | null;
    includePrerelease?: boolean;
}

export interface PackagePlanRemoveParams { projectId: string; expectedContentRevision: number; packageId: string }
export interface PackagePlanDowngradeParams { allowUnityIncompatible?: boolean; projectId: string; expectedContentRevision: number; packageId: string; version: string; repositoryId?: string | null; source?: PackageSourceSelector | null }
export interface PackagePlanResolveParams { projectId: string; expectedContentRevision: number; includePrerelease?: boolean }
export type PackageReinstallSelection = { kind: "packages"; packageIds: string[] } | { kind: "all" };
export interface PackageReinstallSource { packageId: string; source: PackageSourceSelector }
export interface PackagePlanReinstallParams { projectId: string; expectedContentRevision: number; selection: PackageReinstallSelection; sources?: PackageReinstallSource[] }
export type PackageBulkIntent =
    | { kind: "install"; packageId: string; versionRange?: string | null; source?: PackageSourceSelector | null; includePrerelease?: boolean }
    | { kind: "upgrade"; packageId: string; versionRange?: string | null; source?: PackageSourceSelector | null; includePrerelease?: boolean }
    | { kind: "remove"; packageId: string }
    | { kind: "reinstall"; packageId: string; source?: PackageSourceSelector | null };
export interface PackagePlanBulkParams { projectId: string; expectedContentRevision: number; intents: PackageBulkIntent[] }
export interface PackageApplyPlanParams {
    planId: string;
    idempotencyKey: string;
}

export interface UserPackageRecord {
    userPackageId: string;
    sourceRootPath: string;
    packageId: string;
    version: string;
    displayName?: string;
    revision: number;
    archiveSha256: string;
    createdAtMs: number;
    updatedAtMs: number;
}
export interface UserPackageCursor { updatedAtMs: number; userPackageId: string }
export interface UserPackagesListResult { userPackages: UserPackageRecord[]; nextCursor?: UserPackageCursor }
export interface UserPackageResult { userPackage: UserPackageRecord }
export interface UserPackageWriteResult { userPackage: UserPackageRecord; replayed: boolean }
export interface UserPackageUnregisterResult { userPackageId: string; revision: number; unregistered: boolean; replayed: boolean }

export interface UnityInstallation {
    installationId: string;
    executablePath: string;
    filesystemIdentity: string;
    unityVersion: string;
    architecture: string;
    sourceKind: string;
    revision: number;
    observedAtMs: number;
    updatedAtMs: number;
}

export interface UnityInstallationsListResult {
    installations: UnityInstallation[];
    nextCursor?: string;
    replayed: boolean;
    versionOptions?: UnityVersionOptions;
}

export interface UnityVersionOptions {
    versions: string[];
    defaultVersion?: string;
}

export interface UnityInstallationResult { installation: UnityInstallation; replayed: boolean }
export interface UnityInstallationRemoveResult { installationId: string; removed: boolean; replayed: boolean }

export interface ProjectUnityLaunchConfig {
    projectId: string;
    arguments: string[];
    revision: number;
    updatedAtMs: number;
}

export interface ProjectUnityLaunchConfigResult { config: ProjectUnityLaunchConfig; defaultArguments: string[]; effectiveArguments: string[] }
export interface ProjectUnityLaunchConfigMutationResult { config: ProjectUnityLaunchConfig; changed: boolean; replayed: boolean }

export interface UnityWriterState {
    projectId: string;
    state: string;
    evidence: Array<{ kind: string }>;
    checkedAtMs: number;
}

export interface UnityLaunchRecord {
    launchId: string;
    projectId: string;
    installationId: string;
    state: string;
    spawnAccepted: boolean;
    createdAtMs: number;
}

export interface UnityLaunchResult { launch: UnityLaunchRecord; replayed: boolean }

export interface UnityLaunchOptionsResult {
    projectId: string;
    projectRevision: number;
    projectUnityVersion: string;
    exactMatchingInstallations: UnityInstallation[];
    migrationVersionOptions?: UnityMigrationVersionOption[];
}

export interface UnityMigrationVersionOption {
    unityVersion: string;
    installations: Array<{ installationId: string; architecture: string }>;
    defaultInstallationId?: string;
}

export type ProjectUnityMigrationClassificationKind =
    | "patch_or_minor_upgrade"
    | "major_upgrade"
    | "patch_or_minor_downgrade"
    | "major_downgrade"
    | "china_variant_change";

export interface ProjectUnityMigrationPlan {
    targetSdkVersion?: string;
    planId: string;
    projectId: string;
    sourceUnityVersion: string;
    targetUnityVersion: string;
    targetInstallationId: string;
    classification: {
        kind: ProjectUnityMigrationClassificationKind;
        supportedForApply: boolean;
    };
    expiresAtMs: number;
}

export type ProjectsPlanUnityMigrationResult =
    | { kind: "no_change"; currentVersion: string }
    | { kind: "planned"; plan: ProjectUnityMigrationPlan; replayed: boolean };

export interface ProjectsApplyUnityMigrationResult { operationId: string; replayed: boolean }

export interface ExtensionsListResult { extensions: ExtensionRecord[]; nextCursor?: string }

export interface ExtensionPlan {
    resources: { repositories: string[]; templates: string[] };
    installationSource?: import("./index.js").ExtensionInstallationSource;
    installationTerms?: import("./index.js").ExtensionInstallationTerms;
    mcpTools: import("./index.js").McpToolPreview[];
    cliCommands: import("./index.js").McpToolPreview[];
    requiredPermissions: string[];
    optionalPermissions: string[];
    planId: string;
    action: string;
    state: string;
    sourceKind: string;
    extensionId: string;
    version: string;
    apiMajor: number;
    profileVersion: number;
    packageDigest: string;
    dataDisposition: string;
    planFingerprint: string;
    uiProtocol?: string;
}

export interface ExtensionPlanResult { plan: ExtensionPlan }
export interface ExtensionOperationResult { operationId: string; replayed: boolean }
export interface ExtensionGrantResult { extensionId: string; grantRevision: number; state: string; replayed: boolean }
