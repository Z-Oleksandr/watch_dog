// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { decodeStreamRequest } from "../demo/containers.js";
import { createDispatcher } from "../protocol/dispatch.js";
import { REQUEST_TYPE } from "../protocol/messages.js";
import { StreamRegistry } from "../state/streams.js";
import { PortalManager } from "../ui/portals/portal_manager.js";
import { startContainerStdout } from "./docker_stream.js";

/**
 * Follows the rules of the engine: containers are numbered anew for every list,
 * the newest first, and a start request on a channel that is already streaming
 * is ignored.
 */
class FakeEngine {
    dispatch = null;
    containers = [];
    started = [];
    /** Time of the oldest line a new stream sends. */
    firstSecond = 1;
    #listed = [];
    #streams = new Map();

    list() {
        this.#listed = [...this.containers];
        return { list: { ...this.#listed } };
    }

    send(type, message) {
        if (type === REQUEST_TYPE.STOP_CONTAINER_OUTPUT) {
            this.#streams.delete(message);
            return true;
        }
        const { index, channel } = decodeStreamRequest(message);
        if (!this.#streams.has(channel)) {
            this.#streams.set(channel, this.#listed[index]);
            this.started.push(this.#listed[index]);
            this.#sendLine(channel, this.firstSecond);
        }
        return true;
    }

    /** Every running stream sends a line that names its container. */
    log(second) {
        for (const channel of this.#streams.keys()) {
            this.#sendLine(channel, second);
        }
    }

    /** The stream of a container ends by itself; the engine does not tell the panel. */
    end(name) {
        for (const [channel, streaming] of this.#streams) {
            if (streaming === name) {
                this.#streams.delete(channel);
            }
        }
    }

    dropConnection() {
        this.#streams.clear();
    }

    #sendLine(channel, second) {
        const time = `2027-01-01T10:00:0${second}.000000000Z`;
        const line = `${time} from ${this.#streams.get(channel)}`;
        this.dispatch(JSON.stringify({ data_type: channel, log_line: line }));
    }
}

describe("startContainerStdout", () => {
    let engine;
    let portals;
    let ctx;
    let buttons;

    beforeEach(() => {
        vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
        engine = new FakeEngine();
        const streams = new StreamRegistry();
        portals = new PortalManager({
            onClosed: (channel) => {
                streams.close(channel);
                engine.send(REQUEST_TYPE.STOP_CONTAINER_OUTPUT, channel);
            },
        });
        engine.dispatch = createDispatcher({
            handlers: {},
            isStreamChannel: (channel) => streams.has(channel),
            onStreamLine: (channel, line) =>
                portals.open(channel, streams.nameFor(channel)).addLine(line),
        });
        buttons = [0, 1, 2].map(() => ({ assign: vi.fn() }));
        ctx = {
            display: { writeLine: vi.fn(), pendingChoice: vi.fn() },
            controls: { buttons },
            transport: engine,
            streams,
            portals,
            stores: {},
            request: async () => engine.list(),
        };
    });

    afterEach(() => {
        portals.closeAll();
        vi.useRealTimers();
    });

    /** Lists the containers and selects one, as the operator does with + and select. */
    async function select(name) {
        await startContainerStdout(ctx, new AbortController().signal, vi.fn());
        const [next, , choose] = buttons.map((button) => button.assign.mock.calls.at(-1)[0]);
        for (let i = 0; i < engine.containers.indexOf(name); i++) {
            next();
        }
        choose();
    }

    /** Title and lines of every window, without the times. */
    function windows() {
        vi.advanceTimersByTime(100);
        return Object.fromEntries(
            [...document.querySelectorAll(".portal")].map((root) => [
                root.querySelector("p").textContent,
                [...root.querySelector(".log-container").children].map(
                    (line) => line.textContent.split("=> ")[1]
                ),
            ])
        );
    }

    it("opens_a_window_for_a_container_that_took_over_the_number_of_another", async () => {
        engine.containers = ["shop"];
        await select("shop");
        engine.containers = ["mail", "shop"];
        await select("mail");
        engine.log(2);
        expect(windows()).toEqual({
            shop: ["from shop", "from shop"],
            mail: ["from mail", "from mail"],
        });
    });

    it("finds_the_window_of_a_container_whose_number_changed", async () => {
        engine.containers = ["shop"];
        await select("shop");
        portals.get(ctx.streams.channels()[0]).minButton.click();
        engine.containers = ["mail", "shop"];
        await select("shop");
        expect(document.querySelectorAll(".portal")).toHaveLength(1);
        expect(document.querySelector(".portal--minimized")).toBeNull();
        expect(engine.started).toEqual(["shop"]);
    });

    it("never_shows_lines_under_another_name_after_a_lost_connection", async () => {
        engine.containers = ["shop"];
        await select("shop");
        engine.dropConnection();
        engine.containers = ["mail", "shop"];
        await select("mail");
        await select("shop");
        expect(windows()).toEqual({ shop: ["from shop"], mail: ["from mail"] });
    });

    it("continues_in_the_same_window_after_a_lost_connection", async () => {
        engine.containers = ["shop"];
        await select("shop");
        engine.log(2);
        engine.dropConnection();
        await select("shop");
        expect(engine.started).toEqual(["shop", "shop"]);
        expect(document.querySelectorAll(".portal")).toHaveLength(1);
        expect(windows()).toEqual({ shop: ["from shop"] });
    });

    it("starts_over_after_a_lost_connection_even_if_only_newer_lines_come", async () => {
        engine.containers = ["shop"];
        await select("shop");
        engine.dropConnection();
        portals.loseStreams();
        engine.firstSecond = 5;
        await select("shop");
        engine.log(6);
        expect(windows()).toEqual({ shop: ["from shop", "from shop"] });
    });

    it("follows_a_container_again_whose_stream_had_ended", async () => {
        engine.containers = ["shop"];
        await select("shop");
        engine.end("shop");
        engine.containers = ["mail", "shop"];
        await select("shop");
        engine.log(2);
        expect(windows()).toEqual({ shop: ["from shop", "from shop"] });
    });

    it("uses_no_channel_twice", async () => {
        engine.containers = ["shop"];
        await select("shop");
        const [first] = ctx.streams.channels();
        portals.close(first);
        await select("shop");
        expect(ctx.streams.channels()).not.toContain(first);
    });
});
