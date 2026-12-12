import type { ExtensionPlan } from "./core-models.js";
import type { ExtensionInstallationSource, ExtensionLocalization } from "./extension-sources.js";

export interface ExtensionInstallationTerms { title: string; text: string }
export interface ExtensionEntry {
    name: string;
    title: string;
    description: string;
    inputSchema: unknown;
    outputSchema: unknown;
}

export interface ExtensionPage { id: string; title: string; components: string[] }

export type ExtensionRunMode = "resource" | "on_demand" | "follow_core" | "follow_gui" | "follow_cli" | "follow_mcp";

/** Changes computed by Core against the installed package when creating an update plan.
 * Changed keys include additions, removals and edits. An absent previousSource denotes a local file. */
export interface ExtensionUpdateReview {
    previousVersion: string;
    previousSource?: string;
    previousRunMode: ExtensionRunMode;
    previousAuthor: string;
    author: string;
    changedPages: string[];
    changedCliCommands: string[];
    changedMcpTools: string[];
    changedRepositories: string[];
    changedTemplates: string[];
}

export interface ExtensionContributions {
    runMode: ExtensionRunMode;
    archiveDigest: string;
    pages: ExtensionPage[];
    mcpTools: ExtensionEntry[];
    cliCommands: ExtensionEntry[];
    resources: { repositories: string[]; templates: string[] };
}

export interface ExtensionRecord extends ExtensionContributions {
    extensionId: string;
    version: string;
    apiMajor: number;
    displayName: string;
    description?: string;
    localizations?: Record<string, ExtensionLocalization>;
    packageDigest: string;
    desiredState: "installed_disabled" | "enabled" | "uninstalling";
    quarantineState: "clear" | "quarantined";
    runtimeState: "stopped" | "starting" | "running" | "stopping" | "crashed";
    lifecycleGeneration: number;
    revision: number;
}

export interface ExtensionResult {
    installationSource?: ExtensionInstallationSource;
    extension: ExtensionRecord;
}

export type PageNode = { id: string } & (
    | { type: "section"; title: string; children: PageNode[] }
    | { type: "form"; children: PageNode[] }
    | { type: "text" | "error"; text: string }
    | { type: "button"; label: string; action: string; disabled?: boolean }
    | { type: "input"; label: string; value: string; required?: boolean }
    | { type: "checkbox"; label: string; checked: boolean }
    | { type: "file"; label: string; value: string; extensions?: string[] }
    | { type: "table"; columns: string[]; rows: string[][]; previousAction?: string; nextAction?: string }
    | { type: "detail"; label: string; value: string }
    | { type: "progress"; label: string; value?: number }
);

export interface ExtensionPagesOpenParams { extensionId: string; pageId: string; locale: string }
export interface ExtensionPageSession { extensionId: string; pageId: string; sessionId: string }
export type ExtensionPagesRefreshParams = ExtensionPageSession;
export type ExtensionPagesCloseParams = ExtensionPageSession;
export type ExtensionJson = null | boolean | string | number | ExtensionJson[] | { [key: string]: ExtensionJson };
export interface ExtensionPagesDispatchParams extends ExtensionPageSession {
    expectedRevision: number;
    action: string;
    values: Record<string, ExtensionJson>;
    idempotencyKey: string;
}
export interface ExtensionPageResult extends ExtensionPageSession {
    revision: number;
    nodes: PageNode[];
    operationId?: string;
}
export interface ExtensionPagesCloseResult { closed: boolean }
export interface ExtensionInstallOptions { enable?: boolean; dataChoice?: "reuse" | "fresh" }
export type ExtensionSourceOptions = ExtensionInstallOptions & { onboarding?: boolean };
export interface ExtensionEnableOptions { recover?: boolean; onboarding?: boolean }
export interface ExtensionPlanUpdateParams {
    extensionId: string;
    expectedRevision: number;
    packagePath?: string;
    url?: string;
    version?: string;
    expectedSourceFingerprint?: string;
    dataChoice?: "reuse" | "fresh";
}
export type UnitySessionsCurrentParams = Record<string, never>;
export interface UnitySessionsCurrentResult { editorCount: number; currentSession: { projectId: string; startedAtMs: number } | null }
