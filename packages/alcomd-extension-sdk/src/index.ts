/** Native process protocol v1. The transport only reads stdin and writes stdout. */
import type { NativeRpcMethods, PageNode } from "@alcomd/sdk";

export type { PageNode };
type Fields = Record<string, unknown>;
type Outcome = "started" | "waiting" | "succeeded" | "failed" | "cancelled" | "unknown";
type Activity = { eventId: string; action: string; step: string; outcome: Outcome; details?: string };
type Report = { accepted: boolean; executionId: string };
type Send = (method: string, params: Fields) => Promise<unknown>;
type Frame = { id: string; method?: string; params?: Fields; result?: unknown; error?: { code: string; message: string } };

const runModes = ["on_demand", "follow_core"] as const;
export type RunMode = typeof runModes[number];

export interface Hello {
    runMode: RunMode;
    protocol: 1;
    extensionId: string;
    instanceId: string;
    packageDigest: string;
    dataDirectory: string;
}

export interface Invocation {
    kind: "cli" | "mcp";
    name: string;
    handler: string;
    arguments: Fields;
}

export interface Page {
    extensionId: string;
    pageId: string;
    sessionId: string;
    locale: string;
}

export interface PageAction extends Page {
    expectedRevision: number;
    action: string;
    values: Record<string, string | boolean>;
}

export interface Backend {
    start?(context: Context): Promise<void> | void;
    shutdown?(reason: string): Promise<void> | void;
    invoke?(input: Invocation, context: Context): Promise<Fields> | Fields;
    render?(page: Page, context: Context): Promise<PageNode[]> | PageNode[];
    dispatch?(action: PageAction, context: Context): Promise<PageNode[]> | PageNode[];
    close?(page: Page): Promise<void> | void;
}

export class BackendError extends Error {
    readonly code: string;
    constructor(code: string) {
        super(code);
        this.code = code;
    }
}

function activities(send: Send) {
    function report(event: Activity, executionId?: string) {
        return send("activity.report", { ...event, executionId }) as Promise<Report>;
    }
    async function start(action: string, step = "start", eventId = crypto.randomUUID() as string) {
        const { executionId } = await report({ action, step, outcome: "started", eventId });
        const emit = (outcome: Outcome) => (step: string, details?: string, eventId = crypto.randomUUID() as string) =>
            report({ action, step, outcome, details, eventId }, executionId);
        return { executionId, step: emit("waiting"), complete: emit("succeeded"), fail: emit("failed"), cancel: emit("cancelled") };
    }
    return { start, report };
}

export type TaskProgress = number | { completed: number; total?: number; unit: "files" | "bytes" | "steps" };
export interface TaskReporter {
    progress(value: TaskProgress): Promise<{ cancelRequested: boolean }>;
}

export interface Context {
    readonly hello: Readonly<Hello>;
    readonly signal: AbortSignal;
    readonly executionId?: string;
    readonly activity: ReturnType<typeof activities>;
    /** For an idempotent mutation, supply a stable step ID and omit the Core key. */
    request<K extends keyof NativeRpcMethods>(
        method: K,
        ...input: NativeRpcMethods[K]["params"] extends { idempotencyKey: string }
            ? [params: Omit<NativeRpcMethods[K]["params"], "idempotencyKey">, stepId: string]
            : [params: NativeRpcMethods[K]["params"]]
    ): Promise<NativeRpcMethods[K]["result"]>;
    /** Persist a launch condition. This never keeps Core alive. */
    setRunMode(mode: RunMode): Promise<void>;
    /** Register independent work with the Core operation system. */
    task(id: string): Promise<{
        operationId: string;
        signal: AbortSignal;
        progress(value: TaskProgress): Promise<{ cancelRequested: boolean }>;
        /** Register all weighted children before reporting work on any of them. */
        child(options: { title: string; weight: number }): Promise<TaskReporter>;
        complete(outcome: "succeeded" | "failed" | "cancelled"): Promise<void>;
    }>;
}

const MAX_FRAME = 1024 * 1024;

export function encodeFrame(message: unknown): Uint8Array {
    const payload = new TextEncoder().encode(JSON.stringify(message));
    if (payload.length === 0 || payload.length > MAX_FRAME) throw new BackendError("resource_limit");
    const bytes = new Uint8Array(payload.length + 4);
    new DataView(bytes.buffer).setUint32(0, payload.length, true);
    bytes.set(payload, 4);
    return bytes;
}

/** Decode fragmented headers and payloads without growing an unbounded receive buffer. */
export async function* decodeFrames(input: AsyncIterable<Uint8Array>): AsyncGenerator<Frame> {
    let buffer = new Uint8Array(4);
    let offset = 0;
    let header = true;
    const decoder = new TextDecoder("utf-8", { fatal: true });
    for await (const chunk of input) {
        let position = 0;
        while (position < chunk.length) {
            const length = Math.min(chunk.length - position, buffer.length - offset);
            buffer.set(chunk.subarray(position, position + length), offset);
            offset += length;
            position += length;
            if (offset < buffer.length) continue;
            offset = 0;
            if (header) {
                const size = new DataView(buffer.buffer).getUint32(0, true);
                if (!size || size > MAX_FRAME) throw new BackendError("resource_limit");
                buffer = new Uint8Array(size);
            } else {
                const frame = JSON.parse(decoder.decode(buffer)) as Frame;
                if (!frame || typeof frame.id !== "string" || !frame.id || frame.id.length > 128) throw new BackendError("invalid_input");
                yield frame;
                buffer = new Uint8Array(4);
            }
            header = !header;
        }
    }
    if (offset || !header) throw new BackendError("interrupted");
}

/** Dispatch responses independently of handlers so callbacks can complete on the same stream. */
export async function serve(
    backend: Backend,
    input: AsyncIterable<Uint8Array>,
    write: (frame: Uint8Array) => void | Promise<void>,
): Promise<void> {
    const pending = new Map<string, (response: Frame) => void>();
    const active = new Map<string, AbortController>();
    const lifetime = new AbortController();
    const transport = new AbortController();
    const tasks = new Map<string, AbortController>();
    let hello: Readonly<Hello> | undefined;
    let output = Promise.resolve();
    const send = (frame: Frame) => {
        const bytes = encodeFrame(frame);
        output = output.then(() => write(bytes));
        return output;
    };
    const channel = (params: Fields, signal: AbortSignal): Send => {
        const callId = typeof params.callId === "string" ? params.callId : undefined;
        const request: Send = (method, body) => new Promise((resolve, reject) => {
            if (signal.aborted || transport.signal.aborted || (lifetime.signal.aborted && method !== "task.complete")) return reject(new BackendError("cancelled"));
            if (pending.size >= 64) return reject(new BackendError("busy"));
            const id = crypto.randomUUID();
            const timeout = setTimeout(() => fail(new BackendError("timed_out")), 30_000);
            function finish() {
                pending.delete(id);
                clearTimeout(timeout);
                signal.removeEventListener("abort", cancel);
            }
            function fail(error: unknown) { finish(); reject(error); }
            function cancel() { fail(new BackendError("cancelled")); }
            signal.addEventListener("abort", cancel, { once: true });
            pending.set(id, frame => {
                finish();
                if (frame.error) reject(new BackendError(frame.error.code));
                else resolve(frame.result);
            });
            try {
                void send({ id, method, params: { ...body, callId } }).catch(fail);
            } catch (error) {
                fail(error);
            }
        });
        return request;
    };
    const context = (params: Fields, signal: AbortSignal): Context => {
        if (!hello) throw new BackendError("invalid_input");
        const request = channel(params, signal);
        return {
            hello, signal,
            async setRunMode(mode) {
                if (!runModes.includes(mode)) throw new BackendError("invalid_input");
                const saved = await request("lifecycle.setMode", { mode }) as { mode: RunMode };
                if (saved.mode !== mode) throw new BackendError("invalid_input");
            },
            executionId: typeof params.executionId === "string" ? params.executionId : undefined,
            activity: activities(request),
            request: ((method: string, args: Fields, stepId?: string) =>
                request("core.request", { method, params: args, stepId })) as Context["request"],
            async task(taskId) {
                if (tasks.has(taskId)) throw new BackendError("busy");
                const controller = new AbortController();
                tasks.set(taskId, controller);
                try {
                    const { operationId } = await request("task.start", { taskId }) as { operationId: string };
                    // The invocation can return while its job continues. The final report
                    // still needs to reach Core after cancellation has been requested.
                    const background = channel({}, lifetime.signal);
                    const report = async (value: unknown) => {
                        const status = await background("task.progress", { taskId, value }) as { cancelRequested: boolean };
                        if (status.cancelRequested) controller.abort();
                        return status;
                    };
                    let nextChild = 1;
                    return {
                        operationId,
                        signal: AbortSignal.any([lifetime.signal, controller.signal]),
                        progress: report,
                        async child({ title, weight }) {
                            const childId = nextChild++;
                            await report({ childId, title, weight });
                            return { progress: value => report({ childId, value }) };
                        },
                        async complete(outcome) {
                            await channel({}, transport.signal)("task.complete", { taskId, outcome });
                            tasks.delete(taskId);
                        },
                    };
                } catch (error) {
                    tasks.delete(taskId);
                    throw error;
                }
            },
        };
    };
    let startup = Promise.resolve();
    async function handle(frame: Frame, signal: AbortSignal) {
        await startup;
        if (signal.aborted || lifetime.signal.aborted) throw new BackendError("cancelled");
        const params = frame.params ?? {};
        const ctx = context(params, signal);
        switch (frame.method) {
            case "entry.invoke":
                if (backend.invoke) return backend.invoke(params as unknown as Invocation, ctx);
                break;
            case "pages.open":
            case "pages.refresh":
                if (backend.render) return { nodes: await backend.render(params as unknown as Page, ctx) };
                break;
            case "pages.dispatch":
                if (backend.dispatch) return { nodes: await backend.dispatch(params as unknown as PageAction, ctx) };
                break;
            case "pages.close":
                await backend.close?.(params as unknown as Page);
                return {};
        }
        throw new BackendError("invalid_input");
    }
    let shutdown: Promise<void> | undefined;
    let finish!: () => void;
    let fail!: (error: unknown) => void;
    const stopped = new Promise<void>((resolve, reject) => { finish = resolve; fail = reject; });
    const source = input[Symbol.asyncIterator]();
    async function read() {
        for await (const frame of decodeFrames({ [Symbol.asyncIterator]: () => source })) {
            if (transport.signal.aborted) return;
            const { id, method, params } = frame;
            if (!method) { pending.get(id)?.(frame); continue; }
            if (shutdown) continue;
            if (method === "hello") {
                if (hello || !params || params.protocol !== 1 || !runModes.includes(params.runMode as RunMode) || !["extensionId", "instanceId", "packageDigest", "dataDirectory"]
                    .every(key => typeof params[key] === "string" && params[key])) throw new BackendError("invalid_input");
                hello = Object.freeze(params as unknown as Hello);
                await send({ id, result: hello });
                startup = Promise.resolve().then(() => backend.start?.(context({}, lifetime.signal)));
                void startup.catch(error => { if (!lifetime.signal.aborted) fail(error); });
                continue;
            }
            if (method === "shutdown") {
                lifetime.abort();
                for (const controller of active.values()) controller.abort();
                // Keep reading callback replies while the backend reports terminal task states.
                shutdown = Promise.resolve().then(() => backend.shutdown?.(String(params?.reason)))
                    .then(() => send({ id, result: {} }));
                void shutdown.then(finish, fail);
                continue;
            }
            if (method === "cancel") {
                if (typeof params?.taskId === "string") tasks.get(params.taskId)?.abort();
                else if (typeof params?.requestId === "string") active.get(params.requestId)?.abort();
                await send({ id, result: {} });
                continue;
            }
            if (!hello || active.size >= 8 || active.has(id)) {
                await send({ id, error: { code: "busy", message: "Request unavailable" } });
                continue;
            }
            const controller = new AbortController();
            active.set(id, controller);
            void handle(frame, controller.signal)
                .then(result => send({ id, result }))
                .catch(error => send({ id, error: { code: error instanceof BackendError ? error.code : "internal_error", message: "Backend request failed" } }))
                .catch(fail)
                .finally(() => active.delete(id));
        }
    }
    try {
        await Promise.race([read(), stopped]);
    } finally {
        transport.abort();
        lifetime.abort();
        // A pending stdin read must not keep the process alive after a failed start.
        if ("destroy" in input && typeof input.destroy === "function") input.destroy();
        void source.return?.().catch(() => {});
        for (const controller of active.values()) controller.abort();
        for (const [id, reply] of pending) reply({ id, error: { code: "interrupted", message: "Pipe closed" } });
        if (shutdown) await shutdown;
        else await backend.shutdown?.("eof");
        await output;
    }
}
