// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";

import { readFlag, writeFlag } from "./storage.js";

describe("remembered flags", () => {
    beforeEach(() => localStorage.clear());

    it("returns_null_for_an_unknown_key", () => {
        expect(readFlag("missing")).toBeNull();
    });

    it("returns_what_was_written", () => {
        writeFlag("on", true);
        writeFlag("off", false);
        expect([readFlag("on"), readFlag("off")]).toEqual([true, false]);
    });

    it("works_without_storage", () => {
        vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
            throw new Error("blocked");
        });
        vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
            throw new Error("blocked");
        });
        expect(() => writeFlag("on", true)).not.toThrow();
        expect(readFlag("on")).toBeNull();
    });
});
