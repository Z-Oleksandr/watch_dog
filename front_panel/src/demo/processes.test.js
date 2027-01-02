import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DATA_TYPE, PROCESS_ORDER, validateFrame } from "../protocol/messages.js";
import {
    FIRST_PROCESS_LIST_DELAY_MS,
    PROCESS_LIST_INTERVAL_MS,
    PROCESS_LIST_ROWS,
    PROCESSES,
} from "./config.js";
import { ProcessListStream } from "./processes.js";
import { Random } from "./random.js";

const BY_CPU = 0;
const BY_RAM = 1;
const BY_GPU = 2;

describe("ProcessListStream", () => {
    let frames;
    let stream;

    beforeEach(() => {
        vi.useFakeTimers();
        frames = [];
        stream = new ProcessListStream({
            random: new Random(3),
            emit: (frame) => frames.push(frame),
        });
    });
    afterEach(() => vi.useRealTimers());

    it("sends_valid_lists_at_the_cadence_of_the_engine", () => {
        stream.start(BY_CPU);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS - 1);
        expect(frames).toEqual([]);
        vi.advanceTimersByTime(1 + 2 * PROCESS_LIST_INTERVAL_MS);
        expect(frames).toHaveLength(3);
        for (const frame of frames) {
            expect(frame.data_type).toBe(DATA_TYPE.PROCESS_LIST);
            expect(validateFrame(frame).ok).toBe(true);
        }
    });

    it.each([
        [BY_CPU, PROCESS_ORDER.CPU],
        [BY_RAM, PROCESS_ORDER.RAM],
        [BY_GPU, PROCESS_ORDER.GPU],
    ])("ranks_every_process_for_request_%i", (message, order) => {
        stream.start(message);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
        const [{ processes, order: sentOrder }] = frames;
        const values = processes.map((process) => process[order] ?? -1);
        expect(sentOrder).toBe(order);
        expect(processes).toHaveLength(PROCESS_LIST_ROWS);
        expect(values).toEqual([...values].sort((a, b) => b - a));
    });

    it("answers_a_change_of_order_at_once", () => {
        stream.start(BY_CPU);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
        stream.start(BY_RAM);
        expect(frames.map(({ order }) => order)).toEqual([PROCESS_ORDER.CPU, PROCESS_ORDER.RAM]);
    });

    it("sends_nothing_early_when_the_order_changes_before_the_first_list", () => {
        stream.start(BY_CPU);
        stream.start(BY_RAM);
        expect(frames).toEqual([]);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
        expect(frames.map(({ order }) => order)).toEqual([PROCESS_ORDER.RAM]);
    });

    it("sends_nothing_extra_when_the_same_order_is_requested_again", () => {
        stream.start(BY_CPU);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
        stream.start(BY_CPU);
        expect(frames).toHaveLength(1);
    });

    it("ignores_an_unknown_order", () => {
        expect(stream.start(3)).toBe(false);
        expect(vi.getTimerCount()).toBe(0);
    });

    it("leaves_no_timer_behind_when_stopped", () => {
        stream.start(BY_CPU);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
        stream.stop();
        expect(vi.getTimerCount()).toBe(0);
    });

    it("starts_again_as_if_for_the_first_time", () => {
        stream.start(BY_CPU);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
        stream.stop();
        stream.start(BY_CPU);
        stream.start(BY_RAM);
        expect(frames).toHaveLength(1);
    });

    it("has_processes_beyond_the_listed_rows", () => {
        expect(PROCESSES.length).toBeGreaterThan(PROCESS_LIST_ROWS);
    });
});
