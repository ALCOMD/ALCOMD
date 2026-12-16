import type { Operation } from "./core-models.js";
import type { RpcError } from "./index.js";

/** Match a running batch to its operation.created event without publishing its idempotency key. */
export type BatchMethod = "projects.refreshAll" | "repositories.refreshAll" | "repositories.listImport.preview"
    | "repositories.listImport.apply" | "unity.installations.refresh";

export async function batchTag(method: BatchMethod, idempotencyKey: string): Promise<string> {
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`${method}\n${idempotencyKey}`));
    return Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, "0")).join("");
}

export type CoreEventAggregateKind = "operation" | "project" | "repository" | "unity-installation"
    | "project-unity-launch-config" | "project-template" | "user-package";

export interface CoreEvent {
    sequence: number;
    eventId: string;
    kind: string;
    aggregateKind: CoreEventAggregateKind;
    aggregateId: string;
    aggregateRevision: number;
    occurredAtMs: number;
    payload: Record<string, unknown>;
}

export interface EventsCursor {
    instanceId: string;
    sequence: number;
    resourcesRevision: number;
}

export type EventInvalidation = "extensions" | "operation-log";

export interface EventsSubscribeParams {
    cursor?: EventsCursor;
    limit?: number;
}

export interface EventsSubscribeResult {
    subscriptionId: string;
    instanceId: string;
    baselineCursor: EventsCursor;
    resyncRequired: boolean;
}

export interface EventsBatch {
    subscriptionId: string;
    instanceId: string;
    batchId: number;
    events: CoreEvent[];
    invalidatedScopes: EventInvalidation[];
    nextCursor: EventsCursor;
}

export interface EventsClosed {
    subscriptionId: string;
    instanceId: string;
    error: RpcError;
    retryable: boolean;
}

export interface NotificationEnvelope<T> {
    method: "events.batch" | "events.closed";
    params: T;
}

export type EventNotification =
    | { method: "events.batch"; params: EventsBatch }
    | { method: "events.closed"; params: EventsClosed };

export interface OperationsListCursor {
    createdAtMs: number;
    operationId: string;
}

export interface OperationsListParams {
    cursor?: OperationsListCursor;
    limit?: number;
    activeOnly?: boolean;
}

/** Shared envelope shape without redefining the application's Operation DTO. */
export interface OperationsListResult<T = Operation> {
    operations: T[];
    activeCount: number;
    /** Present when another page exists. */
    nextCursor?: OperationsListCursor;
}
