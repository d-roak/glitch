"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const script = fs.readFileSync(path.join(__dirname, "feeds.js"), "utf8");

function browser(fetch, demo = false) {
    const message = {};
    const error = {};
    const pollError = {};
    const handlers = {};
    const timers = [];
    const results = {
        dataset: { demo: String(demo) },
        addEventListener(type, handler) { handlers[type] = handler; },
        querySelector() { return null; },
        replaceChildren() {},
    };
    const elements = { "#message": message, "#error": error, "#poll-error": pollError, "#results": results };
    const context = vm.createContext({
        document: { querySelector: key => elements[key] ?? null },
        location: { protocol: "file:", pathname: "/feeds", search: "?preset=ytd" },
        DOMParser: class {
            parseFromString() { return { querySelector: () => ({ childNodes: [] }) }; }
        },
        fetch,
        clearTimeout() {},
        setTimeout(handler, delay) { timers.push({ handler, delay }); },
    });
    vm.runInContext(script, context);
    const click = dataset => {
        const button = { dataset, disabled: false };
        return handlers.click({ target: { closest: () => button } });
    };
    return { click, message, error, pollError, timers };
}

test("Sync sends only the selected period and immediately announces the job", async () => {
    const calls = [];
    const { click, message } = browser(async (url, options) => {
        calls.push({ url, options });
        if (url.endsWith("/sync")) return { ok: true, json: async () => ({ job_id: 12 }) };
        return { ok: true, json: async () => ({ jobs: [] }), text: async () => "" };
    });
    await click({ sync: "eth-5m", period: "ytd" });
    assert.equal(calls[0].url, "/api/feeds/eth-5m/sync");
    assert.equal(calls[0].options.method, "POST");
    assert.equal(calls[0].options.redirect, "error");
    assert.equal(calls[0].options.headers["Content-Type"], "application/json");
    assert.deepEqual(JSON.parse(calls[0].options.body), { period: "ytd" });
    assert.equal(calls[1].url, "/api/jobs");
    assert.equal(message.textContent, "Job #12 accepted.");
});

test("demo Sync queues an illustrative job without calling fetch", async () => {
    let calls = 0;
    const { click, message } = browser(async () => { calls++; }, true);
    await click({ sync: "eth-5m", period: "30d" });
    assert.equal(calls, 0);
    assert.equal(message.textContent, "Demo job queued for eth-5m (30d).");
});

test("polling schedules the next refresh only while jobs remain active", async () => {
    let running = true;
    const { click, timers } = browser(async url => {
        if (url.endsWith("/sync")) return { ok: true, json: async () => ({ job_id: 12 }) };
        if (url === "/api/jobs") return { ok: true, json: async () => ({ jobs: [{ id: 12, state: running ? "running" : "done" }] }) };
        return { ok: true, text: async () => "" };
    });
    await click({ sync: "eth-5m", period: "30d" });
    await new Promise(setImmediate);
    const next = timers.pop();
    assert.equal(next.delay, 3000);
    running = false;
    await next.handler();
    assert.equal(timers.length, 0);
});
