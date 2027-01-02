import { describe, expect, it } from "vitest";

import { formatLogTimestamp, formatRunTime, formatSecondsToTime, stripAnsi } from "./format.js";

describe("formatSecondsToTime", () => {
    it("formats_days_hours_minutes_seconds", () => {
        expect(formatSecondsToTime(0)).toBe("0 days, 00:00:00 hours");
        expect(formatSecondsToTime(3661)).toBe("0 days, 01:01:01 hours");
        expect(formatSecondsToTime(2 * 86400 + 5)).toBe("2 days, 00:00:05 hours");
    });

    it("never_renders_nan", () => {
        expect(formatSecondsToTime(NaN)).toBe("0 days, 00:00:00 hours");
        expect(formatSecondsToTime(-5)).toBe("0 days, 00:00:00 hours");
    });
});

describe("stripAnsi", () => {
    it("removes_colour_sequences", () => {
        expect(stripAnsi("\x1b[31mred\x1b[0m plain")).toBe("red plain");
    });
});

describe("formatLogTimestamp", () => {
    it("returns_unparseable_input_unchanged", () => {
        expect(formatLogTimestamp("garbage")).toBe("garbage");
    });

    it("formats_iso_timestamps", () => {
        expect(formatLogTimestamp("2025-03-04T05:06:07Z")).toMatch(/2025/);
    });
});

describe("formatRunTime", () => {
    it.each([
        [0, "0s"],
        [59, "59s"],
        [60, "1m"],
        [3599, "59m"],
        [3600, "1h 00m"],
        [8040, "2h 14m"],
        [86_399, "23h 59m"],
        [86_400, "1d 00h"],
        [3_564_000, "41d 06h"],
        [8_639_999, "99d 23h"],
        [8_640_000, "100d"],
    ])("formats_%i_seconds_as_%s", (seconds, text) => {
        expect(formatRunTime(seconds)).toBe(text);
    });
});
