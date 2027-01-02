import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DATA_TYPE, PROCESS_ORDER, validateFrame } from "../protocol/messages.js";
import {
    CPU,
    FIRST_PROCESS_LIST_DELAY_MS,
    PROCESS_CPU_SHARE,
    PROCESS_LIST_INTERVAL_MS,
    PROCESS_LIST_ROWS,
    PROCESSES,
} from "./config.js";
import { SimulatedEngine } from "./engine.js";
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
            readLoad: () => ({ cpu: 300, gpu: 40 }),
            readUptime: () => 86_400,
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

    it("keeps_the_readings_of_every_process_when_the_order_changes", () => {
        const readings = ({ processes }) =>
            new Map(processes.map(({ pid, cpu, ram, gpu }) => [pid, { cpu, ram, gpu }]));
        stream.start(BY_CPU);
        vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
        stream.start(BY_RAM);
        const [before, after] = frames.map(readings);
        const shared = [...after.keys()].filter((pid) => before.has(pid));
        expect(shared.length).toBeGreaterThan(0);
        shared.forEach((pid) => expect(after.get(pid)).toEqual(before.get(pid)));
    });

    describe("next_to_the_gauges", () => {
        const SEEDS = [1, 2, 3, 4, 5];
        const SECONDS = 600;
        const HALF_A_SECOND_MS = 500;
        const total = (processes, key) => processes.reduce((sum, p) => sum + (p[key] ?? 0), 0);

        /**
         * A session of a visitor: what is on screen in every second, and the last
         * stats frame at the arrival of each list.
         */
        function watch(seed) {
            const engine = new SimulatedEngine({ random: new Random(seed), now: () => 0 });
            const moments = [];
            const arrivals = [];
            let list = null;
            let stats = null;
            const following = new ProcessListStream({
                random: engine.forkRandom(),
                readLoad: () => engine.load,
                readUptime: () => engine.uptime,
                emit: ({ processes }) => {
                    list = {
                        cpu: total(processes, "cpu"),
                        ram: total(processes, "ram"),
                        gpu: total(processes, "gpu"),
                    };
                    if (stats) arrivals.push({ list, stats });
                },
            });
            engine.subscribe((frame) => {
                stats = frame;
            });
            following.start(BY_CPU);
            vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS + HALF_A_SECOND_MS);
            for (let second = 0; second < SECONDS; second += 1) {
                moments.push({ list, stats });
                vi.advanceTimersByTime(1000);
            }
            return { moments, arrivals };
        }

        it.each(SEEDS)("seldom_shows_more_cpu_than_the_gauge_with_seed_%s", (seed) => {
            const excess = watch(seed).moments.map(({ list, stats }) => {
                const cores = stats.cpu_usage.reduce((sum, usage) => sum + usage, 0);
                return (list.cpu - cores) / CPU.cores;
            });
            expect(excess.filter((points) => points > 0).length / excess.length).toBeLessThan(0.08);
            expect(excess.filter((points) => points > 3).length / excess.length).toBeLessThan(0.03);
        });

        it.each(SEEDS)("never_shows_more_ram_than_the_gauge_with_seed_%s", (seed) => {
            for (const { list, stats } of watch(seed).moments) {
                expect(list.ram).toBeLessThan(stats.ram_used);
            }
        });

        it.each(SEEDS)("shares_out_the_present_load_with_seed_%s", (seed) => {
            const { arrivals } = watch(seed);
            expect(arrivals.length).toBeGreaterThan(SECONDS / 4);
            for (const { list, stats } of arrivals) {
                const cores = stats.cpu_usage.reduce((sum, usage) => sum + usage, 0);
                expect(Math.abs(list.cpu - PROCESS_CPU_SHARE * cores)).toBeLessThan(2);
                expect(Math.abs(list.gpu - stats.gpu_usage[0])).toBeLessThan(0.5);
            }
        });

        it("has_readings_before_the_first_stats_frame", () => {
            const engine = new SimulatedEngine({ random: new Random(1), now: () => 0 });
            const early = new ProcessListStream({
                random: engine.forkRandom(),
                readLoad: () => engine.load,
                readUptime: () => engine.uptime,
                emit: (frame) => frames.push(frame),
            });
            early.start(BY_CPU);
            vi.advanceTimersByTime(FIRST_PROCESS_LIST_DELAY_MS);
            expect(validateFrame(frames[0]).ok).toBe(true);
            expect(total(frames[0].processes, "cpu")).toBeGreaterThan(0);
            expect(total(frames[0].processes, "gpu")).toBeGreaterThan(0);
        });
    });

    it("has_processes_beyond_the_listed_rows", () => {
        expect(PROCESSES.length).toBeGreaterThan(PROCESS_LIST_ROWS);
    });
});
