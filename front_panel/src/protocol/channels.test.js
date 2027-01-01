import { describe, expect, it } from "vitest";

import { FIRST_STREAM_CHANNEL, encodeStreamRequest } from "./channels.js";
import { DATA_TYPE } from "./messages.js";

describe("channels", () => {
    // Vectors mirror engine/src/docker_mon/stream_container.rs tests.
    it("encodes_the_start_request_the_engine_expects", () => {
        expect(encodeStreamRequest(2, 22)).toBe(29989922);
        expect(encodeStreamRequest(10, 1010)).toBe(10998991010);
        expect(encodeStreamRequest(0, 1000)).toBe(998991000);
    });

    it("keeps_stream_channels_apart_from_the_other_frame_types", () => {
        expect(FIRST_STREAM_CHANNEL).toBeGreaterThan(Math.max(...Object.values(DATA_TYPE)));
    });

    it("rejects_invalid_numbers", () => {
        expect(() => encodeStreamRequest(-1, 1000)).toThrow(RangeError);
        expect(() => encodeStreamRequest(1, 1.5)).toThrow(RangeError);
        expect(() => encodeStreamRequest(10 ** 12, 1000)).toThrow(RangeError);
    });
});
