"use strict";

const results = document.querySelector("#results");
const demo = results.dataset.demo === "true";
const message = document.querySelector("#message");
const error = document.querySelector("#error");
const pollError = document.querySelector("#poll-error");
const filters = results.querySelector(".filters");
filters?.addEventListener("change", event => {
    const { from, to, month, preset } = filters.elements;
    if (event.target === preset && preset.value !== "custom") {
        from.value = "";
        to.value = "";
    } else if (event.target === month) {
        from.value = "";
        to.value = "";
        preset.value = "month";
    } else if (event.target === from || event.target === to) {
        preset.value = "custom";
    }
});
let timer;
let fingerprint;
let generation = 0;
let mutating = false;

async function request(path, options) {
    const response = await fetch(path, { redirect: "error", ...options });
    if (!response.ok) {
        const detail = await response.text();
        throw new Error(`HTTP ${response.status}${detail ? ` · ${detail}` : ""}`);
    }
    return response;
}

async function refresh() {
    const ticket = ++generation;
    try {
        const response = await request("/api/jobs");
        const { jobs } = await response.json();
        if (!Array.isArray(jobs)) throw new Error("Job response did not contain a jobs list.");
        if (ticket !== generation) return;
        const next = JSON.stringify(jobs);
        if (next !== fingerprint) {
            const page = await request(location.pathname + location.search);
            const html = new DOMParser().parseFromString(await page.text(), "text/html");
            if (ticket !== generation) return;
            const update = html.querySelector("#results");
            if (!update) throw new Error("Dashboard refresh did not return results.");
            const table = results.querySelector(".filters + .table-scroll");
            if (table) {
                const replacement = update.querySelector(".filters + .table-scroll");
                if (!replacement) throw new Error("Dashboard refresh did not return a feed table.");
                table.replaceWith(replacement);
                results.querySelector("#health").replaceChildren(...update.querySelector("#health").childNodes);
            } else {
                results.replaceChildren(...update.childNodes);
            }
            fingerprint = next;
        }
        pollError.textContent = "";
        if (jobs.some(job => job.state === "queued" || job.state === "running")) {
            timer = setTimeout(refresh, 3000);
        }
    } catch (failure) {
        if (ticket !== generation) return;
        pollError.textContent = `Job refresh failed. ${failure.message}`;
        timer = setTimeout(refresh, 3000);
    }
}

results.addEventListener("click", async event => {
    const button = event.target.closest("button[data-sync]");
    if (!button) return;
    const { sync, period } = button.dataset;
    if (demo) {
        message.textContent = `Demo job queued for ${sync} (${period}).`;
        return;
    }
    if (mutating) return;
    mutating = true;
    button.disabled = true;
    clearTimeout(timer);
    ++generation;
    error.textContent = "";
    message.textContent = "";
    try {
        const response = await request(`/api/feeds/${encodeURIComponent(sync)}/sync`, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ period }),
        });
        const { job_id: jobId } = await response.json();
        if (!Number.isSafeInteger(jobId)) throw new Error("Sync response did not include a job ID.");
        message.textContent = `Job #${jobId} accepted.`;
        fingerprint = undefined;
    } catch (failure) {
        error.textContent = `Sync failed. ${failure.message}`;
    } finally {
        button.disabled = false;
        mutating = false;
        refresh();
    }
});

if (!demo && ["http:", "https:"].includes(location.protocol)) refresh();
