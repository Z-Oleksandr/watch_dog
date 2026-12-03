import { spawn } from "node:child_process";
import { once } from "node:events";
import path from "node:path";

import { afterEach, describe, expect, it } from "vitest";

const HOST_ENTRY = path.resolve(import.meta.dirname, "index.js");
const LISTENING_URL = /front_panel listening .*"url":"([^"]+)"/;

let host;

function startHost(env = {}) {
    host = spawn(process.execPath, [HOST_ENTRY], {
        env: {
            ...process.env,
            FRONT_PANEL_PORT: "0",
            FRONT_PANEL_BIND: "127.0.0.1",
            FRONT_PANEL_LOG: "info",
            ENGINE_ADDR: "127.0.0.1:8999",
            ...env,
        },
        stdio: ["ignore", "pipe", "pipe"],
    });
    return host;
}

/** Resolves with the URL the host logs once it accepts connections. */
function listeningUrl(child) {
    return new Promise((resolve, reject) => {
        let output = "";
        const collect = (chunk) => {
            output += chunk;
            const match = LISTENING_URL.exec(output);
            if (match) {
                resolve(match[1]);
            }
        };
        child.stdout.on("data", collect);
        child.stderr.on("data", collect);
        child.once("error", reject);
        child.once("close", (code) =>
            reject(new Error(`host exited with ${code} before listening:\n${output}`))
        );
    });
}

afterEach(async () => {
    if (host && host.exitCode === null && host.signalCode === null) {
        const closed = once(host, "close");
        host.kill("SIGKILL");
        await closed;
    }
    host = undefined;
});

describe("front panel host process", () => {
    it("answers_health_on_the_port_it_reports", async () => {
        const url = await listeningUrl(startHost());
        const res = await fetch(`${url}/health`);
        expect(await res.json()).toEqual({ status: "ok" });
    });

    it.skipIf(process.platform === "win32")("exits_cleanly_on_sigterm", async () => {
        const child = startHost();
        await listeningUrl(child);
        const closed = once(child, "close");
        child.kill("SIGTERM");
        expect(await closed).toEqual([0, null]);
    });

    it("exits_with_code_2_on_an_invalid_port", async () => {
        const [code] = await once(startHost({ FRONT_PANEL_PORT: "70000" }), "close");
        expect(code).toBe(2);
    });
});
