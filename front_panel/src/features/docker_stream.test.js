import { describe, expect, it, vi } from "vitest";

import { StreamRegistry } from "../state/streams.js";
import { startContainerStdout } from "./docker_stream.js";

describe("startContainerStdout", () => {
    it("shows_the_window_of_the_selected_container", async () => {
        const buttons = [{ assign: vi.fn() }, { assign: vi.fn() }, { assign: vi.fn() }];
        const ctx = {
            display: { writeLine: vi.fn(), pendingChoice: vi.fn() },
            controls: { buttons },
            transport: { send: vi.fn(() => true) },
            streams: new StreamRegistry(),
            portals: { show: vi.fn() },
            stores: {},
            request: async () => ({ list: { 0: "web", 1: "database" } }),
        };
        await startContainerStdout(ctx, vi.fn());
        const [plus, , select] = buttons.map((button) => button.assign.mock.calls[0][0]);
        plus();
        select();
        expect(ctx.portals.show).toHaveBeenCalledWith(11);
    });
});
