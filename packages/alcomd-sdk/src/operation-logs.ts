export interface LogsReadParams {
    beforeSequence?: number;
    afterSequence?: number;
    limit?: number;
    filter?: LogFilter;
}

export type LogOutcome = "started" | "succeeded" | "failed" | "cancelled" | "waiting" | "unknown";
export type LogSource = "core_execution" | "core_observation" | "extension_report";
export interface LogExtension {
    extensionId: string;
    version: string;
    packageDigest: string;
    displayName: string;
    localizedNames: Record<string, string>;
}
export type OperationLogType = "read" | "write" | "passive" | "open" | "maintenance";

export interface LogFilter {
    search?: string;
    actor?: string;
    source?: LogSource;
    extensionId?: string;
    relatedExecutionId?: string;
    outcome?: LogOutcome;
    type?: OperationLogType;
}

export interface OperationLogEntry {
    sequence: number;
    entryId: string;
    executionId: string;
    parentExecutionId?: string;
    principalId: string;
    source: LogSource;
    extension?: LogExtension;
    actor: string;
    operationId?: string;
    occurredAtMs: number;
    action: string;
    step: string;
    outcome: LogOutcome;
    target?: { kind: string; id?: string; name?: string; path?: string };
    details?: string;
}

export interface LogsReadResult {
    entries: OperationLogEntry[];
    actors: string[];
    extensionIds: string[];
    highWatermark: number;
    hasMore: boolean;
    nextSequence?: number;
}
