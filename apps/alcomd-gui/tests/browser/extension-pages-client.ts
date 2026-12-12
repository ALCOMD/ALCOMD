import type { ExtensionPageResult, ExtensionPagesDispatchParams, ExtensionPagesOpenParams, ExtensionPageSession, PageNode } from "@alcomd/sdk";

type Method = "open" | "refresh" | "dispatch" | "close";
type Request = { method: Method; params: ExtensionPageSession | ExtensionPagesOpenParams | ExtensionPagesDispatchParams };

export class ExtensionPagesClient {
    readonly requests: Request[] = [];
    disabled = false;
    private readonly sessions = new Map<string, ExtensionPageResult>();
    private readonly waiters = new Map<Method, (() => void)[]>();
    private held?: Method;
    private failure?: string;
    private sequence = 0;

    hold(method: Method) { this.held = method; }
    release(method: Method) {
        if (this.held === method) this.held = undefined;
        for (const resolve of this.waiters.get(method) ?? []) resolve();
        this.waiters.delete(method);
    }
    fail(code: string) { this.failure = code; }
    private async request(method: Method, params: Request["params"]) {
        this.requests.push({ method, params: structuredClone(params) });
        if (this.held === method) await new Promise<void>((resolve) => this.waiters.set(method, [...(this.waiters.get(method) ?? []), resolve]));
        if (this.failure) {
            const code = this.failure;
            this.failure = undefined;
            throw { code, message: "hidden internal data" };
        }
    }
    async open(params: ExtensionPagesOpenParams): Promise<ExtensionPageResult> {
        const sessionId = "fixture-" + ++this.sequence;
        await this.request("open", params);
        const { extensionId, pageId } = params;
        const result = { extensionId, pageId, sessionId, revision: 1, nodes: nodes(extensionId, pageId) };
        this.sessions.set(sessionId, result);
        return structuredClone(result);
    }
    async refresh(params: ExtensionPageSession) {
        await this.request("refresh", params);
        const page = this.sessions.get(params.sessionId);
        if (!page) throw { code: "extension_page_session_stale" };
        return structuredClone(page);
    }
    async dispatch(params: ExtensionPagesDispatchParams) {
        await this.request("dispatch", params);
        const page = this.sessions.get(params.sessionId);
        if (!page || page.revision !== params.expectedRevision) throw { code: "revision_conflict" };
        ++page.revision;
        page.nodes = nodes(params.extensionId, params.pageId, params.values, params.action === "next");
        return structuredClone(page);
    }
    async close(params: ExtensionPageSession) {
        await this.request("close", params);
        return { closed: this.sessions.delete(params.sessionId) };
    }
}

function nodes(extensionId: string, pageId: string, values: ExtensionPagesDispatchParams["values"] = {}, next = false): PageNode[] {
    if (extensionId.includes("mcp") || pageId === "tools") return [{
        id: "clients", type: "section", title: "Client Inspector", children: [
            { type: "table", id: "list", columns: ["Application", "Connection"], rows: next ? [["Example", "mcp-client-02"]] : [["Codex desktop", "mcp-client-01"]], ...(next ? { previousAction: "previous" } : { nextAction: "next" }) },
            { type: "text", id: "connection", text: "Connection mcp-client-01" },
            { type: "button", id: "read", label: "Refresh", action: "inspect" }
        ]
    }];
    return [{
        id: "content", type: "section", title: "Discord Presence", children: [
            { type: "detail", id: "project", label: "Status", value: "Editing project" },
            { type: "progress", id: "connection", label: "Connecting", value: 0.5 },
            { type: "form", id: "settings", children: [
                { type: "checkbox", id: "enabled", label: "Enable presence", checked: values.enabled !== false },
                { type: "input", id: "interval", label: "Refresh interval seconds", value: String(values.interval ?? "15"), required: true },
                { type: "file", id: "package", label: "Text file", value: String(values.package ?? ""), extensions: ["txt"] },
                { type: "error", id: "warning", text: "Choose a project to display" },
                { type: "table", id: "history", columns: ["Activity", "Time"], rows: Array.from({ length: 30 }, (_, index) => ["Editing", String(index)]) },
                { type: "button", id: "save", label: "Save", action: "save" }
            ] }
        ]
    }];
}

declare global { interface Window { extensionPages: ExtensionPagesClient } }
