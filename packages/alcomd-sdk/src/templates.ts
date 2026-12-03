import type { ResourceOrigin } from "./core-models.js";

export const BLANK_PROJECT_TEMPLATE_ID = "com.vrclearn.alcomd.templates.blank";

export interface ProjectTemplateRef {
    recordId: string;
    revision: number;
}

export interface ProjectTemplateDependency {
    packageId: string;
    versionRange: string;
}

export interface ProjectTemplateRecord {
    recordId: string;
    origin: ResourceOrigin;
    id: string;
    name: string;
    editorVersion?: string;
    revision: number;
    locked: boolean;
}

export type ProjectTemplateSource =
    | { kind: "file"; sourceFile: string }
    | { kind: "project"; projectId: string; expectedProjectRevision: number; id: string; name: string; includeAssets?: boolean; lockPackageVersions?: boolean }
    | { kind: "manual"; id: string; name: string; unityVersion: string; dependencies: ProjectTemplateDependency[]; baseTemplate: ProjectTemplateRef };

export type ProjectSource = { kind: "default"; relativePath: string } | { kind: "absolute"; path: string };
export type ProjectTarget = { kind: "default"; name: string } | { kind: "absolute"; parentPath: string; name: string };

export interface ProjectsCreateParams {
    target: ProjectTarget;
    unityVersion: string;
    idempotencyKey: string;
    template?: ProjectTemplateRef;
}

export interface ProjectsCreateResult {
    operationId: string;
    projectId: string;
    replayed: boolean;
}

export interface ProjectTemplatesListParams {
    limit?: number;
    cursor?: string;
}

export interface ProjectTemplatesListResult {
    templates: ProjectTemplateRecord[];
    nextCursor?: string;
}

export interface ProjectTemplatesSaveParams {
    source: ProjectTemplateSource;
    recordId?: string;
    expectedRevision?: number;
    idempotencyKey: string;
}

export interface ProjectTemplateGetParams {
    recordId: string;
    cursor?: string;
    limit?: number;
}

export interface ProjectTemplateGetResult {
    template: ProjectTemplateRecord;
    dependencies: ProjectTemplateDependency[];
    attachments: string[];
    nextCursor: string | null;
}

export interface ProjectTemplateAttachment {
    sourceFile: string;
    targetPath: string;
}

export interface ProjectTemplateEditParams {
    recordId: string;
    expectedRevision: number;
    changes: {
        name?: string;
        setDependencies?: ProjectTemplateDependency[];
        removeDependencies?: string[];
        addAttachments?: ProjectTemplateAttachment[];
        removeAttachments?: string[];
    };
    confirm: boolean;
    idempotencyKey: string;
}

export interface ProjectTemplateOperationAccepted {
    operationId: string;
    replayed: boolean;
}

export type ProjectTemplatesSaveResult = ProjectTemplateOperationAccepted;

export interface ProjectTemplateSaveOperationResult {
    template: ProjectTemplateRecord;
}

export interface ProjectTemplatesExportParams {
    recordId: string;
    revision: number;
    destinationFile: string;
    idempotencyKey: string;
}

export type ProjectTemplatesExportResult = ProjectTemplateOperationAccepted;

export interface ProjectTemplateExportOperationResult {
    recordId: string;
    revision: number;
}

export interface ProjectTemplatesRemoveParams {
    recordId: string;
    expectedRevision: number;
    idempotencyKey: string;
}

export interface ProjectTemplatesRemoveResult {
    recordId: string;
    revision: number;
}
