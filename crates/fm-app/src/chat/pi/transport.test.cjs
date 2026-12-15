"use strict";
// Node >=22.19.0; run from checkout with: node --test crates/fm-app/src/chat/pi/transport.test.cjs
// No provider, network, key helper, Pi installation or credentials required.
const { readFileSync } = require("node:fs");
const { test } = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const guard = readFileSync("crates/fm-app/src/chat/pi/transport.cjs", "utf8");
const target = "http://127.0.0.1:8123/v1/responses";
const other = "http://127.0.0.1:8124/v1/responses";
const model = "synthetic";
const post = { method: "POST", redirect: "follow", body: JSON.stringify({ model, input: [] }) };
function launch(fetch, env = {}) {
    const context = vm.createContext({ URL, fetch, process: { env: {
        FM_SCOUTR_PI_DESTINATION: target, FM_SCOUTR_PI_MODEL: model, ...env,
    } } });
    vm.runInContext(guard, context);
    return context;
}
test("a missing or invalid pin cannot launch", () => {
    for (const bad of ["", "http://localhost:8123/v1/responses", "http://127.0.0.1:80/v1/responses",
            "http://127.0.0.1:65536/v1/responses", target + "?query"]) {
        assert.throws(() => launch(() => {}, { FM_SCOUTR_PI_DESTINATION: bad }));
    }
    assert.throws(() => launch(() => {}, { FM_SCOUTR_PI_MODEL: "" }));
    assert.throws(() => launch(null));
});
test("guard remains active across dispatcher installations; allow only one approved route", async () => {
    let calls = 0;
    const context = launch((url, init) => {
        assert.equal(url, target);
        assert.equal(init.redirect, "error");
        calls++;
    });
    const guarded = context.fetch;
    context.process.env.FM_SCOUTR_PI_DESTINATION = other;
    context.process.env.FM_SCOUTR_PI_MODEL = "other";
    for (let i=0; i<3; i++) {
        // Pi's configureHttpDispatcher calls undici.install more than once.
        if (i) context.fetch = () => { throw new Error("transport replaced"); };
        assert.equal(context.fetch, guarded);
        await context.fetch(target, post);
        await context.fetch(new URL(target), post);
        const before = calls;
        for (const url of [other, target + "/", target + "?q=1", target + "#fragment",
                           target.replace("127.0.0.1", "localhost"), target.replace("http:", "https:"),
                           target.replace("127.0.0.1", "127.0.0.1@invalid.test"),
                           target.replace("/responses", "/completions"), "https://invalid.test/v1/responses"]) {
            await assert.rejects(async () => context.fetch(url, post));
        }
        for (const patch of [{ method:"GET" }, { method:"HEAD" }, { method:"PUT" }, { method:"OPTIONS" },
                            { dispatcher:{} }, { agent:{} }, { body:"{}" }, { body:'{"model":"other"}' },
                            { body: "not JSON" }, { body: Buffer.from(post.body) }]) {
            await assert.rejects(async () => context.fetch(target, { ...post, ...patch }));
        }
        await assert.rejects(async () => context.fetch(target));
        assert.equal(calls, before);
    }
    assert.equal(calls, 6);
    assert.throws(() => vm.runInContext('Object.defineProperty(globalThis,"fetch",{value:()=>true});', context));
});
test("native fetch with a memory-only dispatcher never sends a follow-up to 3xx", async () => {
    const calls = [];
    let status;
    let location;
    // Replace the transport below Node's actual fetch, with no socket implementation.
    const dispatcher = { dispatch(opts, handler) {
        const url = opts.origin + opts.path;
        calls.push(url);
        if (url !== target || opts.method !== "POST") throw new Error("unexpected request");
        const headers = status===200 ? [] : [Buffer.from("Location"), Buffer.from(location)];
        queueMicrotask(() => {
            handler.onConnect(() => {});
            handler.onHeaders(status, headers, () => {}, "test");
            handler.onComplete([]);
        });
        return true;
    } };
    const context = launch((url, init) => fetch(url, { ...init, dispatcher }));
    for (location of [other, target + "/another-path"]) {
        for (status of [200, 301, 302, 303, 307, 308]) {
            const before = calls.length;
            const send = async () => context.fetch(target, { ...post, headers: { authorization: "Bearer SYNTHETIC" } });
            if (status===200) assert.equal((await send()).status, 200);
            else await assert.rejects(send);
            assert.deepEqual(calls.slice(before), [target]);
        }
    }
});
