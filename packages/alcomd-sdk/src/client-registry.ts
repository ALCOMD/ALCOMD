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
