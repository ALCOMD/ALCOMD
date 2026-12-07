export interface ClientConnectionsListParams {
    cursor?: string;
    limit?: number;
}

export interface ClientConnectionSummary {
    connectionId: string;
    connectedAtMs: number;
    clientName?: string;
}

export interface ClientConnectionsListResult {
    coreInstanceId: string;
    items: ClientConnectionSummary[];
    nextCursor?: string;
    coverageIncomplete: boolean;
}

export type ClientCatalogKind = "native" | "ai";
export type ClientCatalogTransport = "ipc" | "stdio" | "http" | "https";
export type ClientCatalogStatus = "offline" | "connecting" | "idle" | "connected" | "active";

export interface ClientCatalogListParams {
    kind?: ClientCatalogKind;
}

export interface ClientCatalogEntry {
    kind: ClientCatalogKind;
    clientName?: string;
    transports: ClientCatalogTransport[];
    status: ClientCatalogStatus;
    connectionCount: number;
}

export interface ClientCatalogListResult {
    items: ClientCatalogEntry[];
    coverageIncomplete: boolean;
}

export interface ClientCatalogDeclareParams {
    installed: boolean;
}

export interface ClientCatalogDeclareResult {
    registered: boolean;
}
