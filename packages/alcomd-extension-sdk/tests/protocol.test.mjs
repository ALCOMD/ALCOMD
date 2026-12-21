import test from "node:test";
import assert from "node:assert/strict";
import { PassThrough } from "node:stream";
import { encodeFrame, decodeFrames, serve } from "../src/index.ts";

async function* bytes(chunks) {
    yield* chunks;
}

test("fragmented and coalesced frames never confuse byte and character lengths", async () => {
    const request = { id: "first", result: { text: "检查" } };
    const encoded = encodeFrame(request);
    const frames = await Array.fromAsync(decodeFrames(bytes([encoded.slice(0, 1), encoded.slice(1, 9),
        Buffer.concat([encoded.slice(9), encodeFrame({ id: "other" })])])));
    assert.deepEqual(frames, [request, { id: "other" }]);
    for (const bad of [encoded.slice(0, -1), Uint8Array.of(0, 0, 0, 0), Uint8Array.of(1, 0, 16, 0)]) {
        await assert.rejects(Array.fromAsync(decodeFrames(bytes([bad]))));
    }
});

test("two in-flight calls preserve their own step, activity, and result IDs", { timeout: 4000 }, async () => {
    const input = new PassThrough();
    const output = new PassThrough();
    const reader = decodeFrames(output);
    async function next() { return (await reader.next()).value; }
    function send(frame) { input.write(encodeFrame(frame)); }
    const stopped = [];
    const serving = serve({
        async invoke(request, ctx) {
            assert.equal(ctx.hello.runMode, "on_demand");
            if (request.name === "mode") {
                await assert.rejects(ctx.setRunMode("resource"), { code: "invalid_input" });
                await ctx.setRunMode("follow_core");
                return { saved: true };
            }
            const result = await ctx.request("state.check", {}, "check");
            const activity = await ctx.activity.start("example");
            await activity.step("dispatch");
            await activity.complete("done");
            return { result, name: request.name };
        },
        shutdown(reason) { stopped.push(reason); },
    }, input, frame => { output.write(frame); });
    const hello = { protocol: 1, extensionId: "dev.test.sample", packageDigest: "f".repeat(64), instanceId: "demo", dataDirectory: "/tmp", runMode: "on_demand" };
    send({ id: "start", method: "hello", params: hello });
    assert.deepEqual(await next(), { id: "start", result: hello });
    send({ id: "mode", method: "entry.invoke", params: { callId: "mode", executionId: "mode", name: "mode" } });
    const follow = await next();
    assert.equal(follow.method, "lifecycle.setMode");
    assert.deepEqual(follow.params, { callId: "mode", mode: "follow_core" });
    send({ id: follow.id, result: { mode: "follow_core" } });
    assert.deepEqual(await next(), { id: "mode", result: { saved: true } });
    for (const id of ["a", "b"]) send({ id, method: "entry.invoke", params: { callId: id, executionId: id, name: id } });
    const callbacks = [await next(), await next()];
    for (const request of callbacks.reverse()) {
        assert.equal(request.method, "core.request");
        assert.equal(request.params.stepId, "check");
        const id = request.params.callId;
        send({ id: request.id, result: id });
        for (const outcome of ["started", "waiting", "succeeded"]) {
            const report = await next();
            assert.equal(report.method, "activity.report");
            assert.equal(report.params.callId, id);
            assert.equal(report.params.outcome, outcome);
            send({ id: report.id, result: { accepted: true, executionId: id } });
        }
        assert.deepEqual(await next(), { id, result: { result: id, name: id } });
    }
    send({ id: "stop", method: "shutdown", params: { reason: "maintenance" } });
    assert.equal((await next()).id, "stop");
    await serving;
    assert.deepEqual(stopped, ["maintenance"]);
    output.end();
});

test("independent work retains its operation and reports cancellation after the request returns", { timeout: 4000 }, async () => {
    const input = new PassThrough();
    const output = new PassThrough();
    const reader = decodeFrames(output);
    const next = async () => (await reader.next()).value;
    const send = value => input.write(encodeFrame(value));
    let job;
    const serving = serve({
        async invoke(_, ctx) {
            job = await ctx.task("independent");
            return { operationId: job.operationId };
        },
    }, input, frame => { output.write(frame); });
    send({ id: "1", method: "hello", params: { protocol: 1, extensionId: "dev.test", instanceId: "backend",
        packageDigest: "f".repeat(64), dataDirectory: "/tmp", runMode: "on_demand" } });
    await next();
    send({ id: "2", method: "entry.invoke", params: { callId: "parent" } });
    const start = await next();
    assert.deepEqual(start.params, { callId: "parent", taskId: "independent" });
    send({ id: start.id, result: { operationId: "operation" } });
    assert.deepEqual(await next(), { id: "2", result: { operationId: "operation" } });
    const progress = job.progress(0.5);
    const update = await next();
    assert.deepEqual(update.params, { taskId: "independent", value: 0.5 });
    send({ id: update.id, result: { cancelRequested: false } });
    await progress;
    assert.equal(job.signal.aborted, false);
    send({ id: "3", method: "cancel", params: { taskId: "independent" } });
    await next();
    assert.equal(job.signal.aborted, true);
    const done = job.complete("cancelled");
    const final = await next();
    assert.deepEqual(final.params, { taskId: "independent", outcome: "cancelled" });
    send({ id: final.id, result: { cancelRequested: true } });
    await done;
    input.end();
    await serving;
    output.end();
});

const handshake = { id: "hello", method: "hello", params: { protocol: 1, extensionId: "dev.test",
    instanceId: "backend", packageDigest: "f".repeat(64), dataDirectory: "/tmp", runMode: "follow_core" } };

test("weighted children send independent work reports on the same task and share cancellation", { timeout: 4000 }, async () => {
    const input = new PassThrough();
    const output = new PassThrough();
    const reader = decodeFrames(output);
    const next = async () => (await reader.next()).value;
    const send = frame => input.write(encodeFrame(frame));
    let job;
    const serving = serve({
        async invoke(_, ctx) {
            job = await ctx.task("batch");
            return {};
        },
    }, input, frame => { output.write(frame); });
    send(handshake);
    await next();
    send({ id: "call", method: "entry.invoke", params: { callId: "parent" } });
    send({ id: (await next()).id, result: { operationId: "operation" } });
    assert.equal((await next()).id, "call");
    const check = async (promise, value, cancelRequested = false) => {
        const frame = await next();
        assert.equal(frame.method, "task.progress");
        assert.deepEqual(frame.params, { taskId: "batch", value });
        send({ id: frame.id, result: { cancelRequested } });
        return promise;
    };
    const a = await check(job.child({ title: "Download", weight: 3 }), { childId: 1, title: "Download", weight: 3 });
    const b = await check(job.child({ title: "Import", weight: 1 }), { childId: 2, title: "Import", weight: 1 });
    const received = { completed: 3, unit: "bytes" };
    await check(a.progress(received), { childId: 1, value: received });
    const bytes = { completed: 4, total: 10, unit: "bytes" };
    await check(a.progress(bytes), { childId: 1, value: bytes });
    await check(b.progress(0.25), { childId: 2, value: 0.25 }, true);
    assert.equal(job.signal.aborted, true);
    const done = job.complete("cancelled");
    send({ id: (await next()).id, result: {} });
    await done;
    input.end();
    await serving;
    output.end();
});

test("startup failure closes idle stdin and rejects serve", { timeout: 4000 }, async () => {
    const input = new PassThrough();
    const stopped = [];
    const serving = serve({
        async start() { throw new Error("startup failed"); },
        shutdown(reason) { stopped.push(reason); },
    }, input, () => {});
    input.write(encodeFrame(handshake));
    await assert.rejects(serving, /startup failed/);
    assert.equal(input.destroyed, true);
    assert.deepEqual(stopped, ["eof"]);
});

test("shutdown drains task completion replies before acknowledging", { timeout: 4000 }, async () => {
    const input = new PassThrough();
    const output = new PassThrough();
    const reader = decodeFrames(output);
    const next = async () => (await reader.next()).value;
    const send = frame => input.write(encodeFrame(frame));
    let job;
    const serving = serve({
        async invoke(_, ctx) {
            job = await ctx.task("work");
            return {};
        },
        async shutdown() {
            assert.equal(job.signal.aborted, true);
            await assert.rejects(job.progress(0.5), { code: "cancelled" });
            await job.complete("cancelled");
        },
    }, input, frame => { output.write(frame); });
    send(handshake);
    await next();
    send({ id: "call", method: "entry.invoke", params: { callId: "parent" } });
    send({ id: (await next()).id, result: { operationId: "operation" } });
    assert.equal((await next()).id, "call");
    send({ id: "stop", method: "shutdown", params: { reason: "maintenance" } });
    const complete = await next();
    assert.equal(complete.method, "task.complete");
    assert.deepEqual(complete.params, { taskId: "work", outcome: "cancelled" });
    send({ id: complete.id, result: {} });
    assert.deepEqual(await next(), { id: "stop", result: {} });
    await serving;
    output.end();
});
