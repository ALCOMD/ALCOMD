export type RepositoryListFormat = "native" | "legacy";
export interface RepositoryConfiguration { displayName: string | null; enabled: boolean; disabledPackageIds: string[] }
/** Bounded repository configuration and legacy text-list exchange. */
export interface RepositoryListEntry {
    credentialsConfigured?: boolean;
    configuration?: RepositoryConfiguration;
    line: number;
    status: "candidate" | "duplicate" | "invalid" | "unsupported";
    source?: { kind: "remote"; url: string } | { kind: "local"; path: string };
    reason?: string;
}

/** Write-only repository request headers. */
export interface RepositoryCredentials {
    headers: Record<string, string>;
}
export interface RepositorySetDisplayNameParams {
    repositoryId: string;
    expectedRevision: number;
    idempotencyKey: string;
    displayName: string | null;
}
export interface RepositoryListInspection { format: RepositoryListFormat; entries: RepositoryListEntry[]; ignoredLines: number; fingerprint: string }
export interface RepositoryListImportPreviewParams {
    path: string;
    expectedFingerprint: string;
    idempotencyKey: string;
    overwriteExisting?: boolean;
    previousPreviewId?: string;
}
export interface RepositoryListImportPackagesParams { previewId: string; line: number; offset: number }
export interface RepositoryListImportPackagesResult { packages: string[] }
export interface RepositoryListImportPreviewItem {
    line: number;
    status: "ready" | "update" | "existing" | "failed" | "unprocessed";
    name?: string;
    packageCount?: number;
    packages?: string[];
    code?: string;
}
export interface RepositoryListImportPreview { previewId: string; items: RepositoryListImportPreviewItem[] }
export interface RepositoryListImportParams { previewId: string; idempotencyKey: string }
export type RepositoryListImportItem =
    | { line: number; status: "added" | "existing" | "updated" | "unprocessed" }
    | { line: number; status: "failed" | "unknown"; code: string };
export interface RepositoryListImportResult { items: RepositoryListImportItem[] }
export interface RepositoryListCancelParams { idempotencyKey: string }
export interface RepositoryListCancelResult { stopped: boolean }
export interface RepositoryRefreshAllParams { idempotencyKey: string }
export type RepositoryRefreshAllItem =
    | { repositoryId: string; status: "refreshed" }
    | { repositoryId: string; status: "failed"; code: string };
export interface RepositoryRefreshAllResult { items: RepositoryRefreshAllItem[] }
export interface RepositoryListPreview {
    exportableCount: number;
    byteCount: number;
    fingerprint: string;
}
export interface RepositoryListExportResult { exportedCount: number; byteCount: number; sha256: string }
