import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Needle } from "./needle.js";

const MOVE_MS = 600;
const GLIDE_MS = 900;
const FRAME_MS = 10;
const EASED_HALFWAY = 1 - Math.pow(0.5, 3);

describe("Needle", () => {
    let needle;

    beforeEach(() => {
        vi.useFakeTimers({ toFake: ["performance"] });
        needle = new Needle(0, 1000);
    });

    afterEach(() => {
        vi.useRealTimers();
    });

    /** Draws frames for a while and returns where the needle stood in each. */
    function frames(ms, frameMs = FRAME_MS) {
        const places = [];
        for (let passed = 0; passed < ms; passed += frameMs) {
            vi.advanceTimersByTime(frameMs);
            needle.step(performance.now());
            places.push(needle.place);
        }
        return places;
    }

    const largestStep = (places) =>
        Math.max(...places.slice(1).map((at, i) => Math.abs(at - places[i])));

    describe("on an unchanged dial", () => {
        it.each([
            [0, 800],
            [950, 20],
        ])("moves_quickly_from_%s_to_%s", (from, to) => {
            needle.jumpTo(from);
            needle.moveTo(to);
            frames(MOVE_MS / 2);
            const halfway = from + (to - from) * EASED_HALFWAY;
            expect(needle.value).toBeCloseTo(halfway);
            expect(needle.place).toBeCloseTo(halfway / 1000);
            frames(MOVE_MS / 2);
            expect([needle.value, needle.place]).toEqual([to, to / 1000]);
            expect(needle.isMoving).toBe(false);
        });

        it("does_not_move_back_for_a_frame_from_before_the_start", () => {
            needle.jumpTo(300);
            needle.moveTo(900);
            needle.step(performance.now() - 15);
            expect([needle.value, needle.place]).toEqual([300, 0.3]);
        });

        it.each([
            ["beyond_the_end", 300, 5000, 1000],
            ["below_the_start", 700, -4000, 0],
        ])("moves_no_faster_to_a_value_%s", (_name, from, beyond, edge) => {
            const stepsTo = (value) => {
                needle.jumpTo(from);
                needle.moveTo(value);
                return frames(MOVE_MS);
            };
            expect(stepsTo(beyond)).toEqual(stepsTo(edge));
        });

        it.each([
            ["beyond_the_end", 5000, 500, 1],
            ["below_the_start", -4000, 500, 0],
        ])("leaves_the_edge_at_once_after_a_value_%s", (_name, beyond, value, edge) => {
            needle.jumpTo(beyond);
            expect(needle.place).toBe(edge);
            needle.moveTo(value);
            expect(Math.abs(frames(FRAME_MS)[0] - edge)).toBeGreaterThan(0.02);
        });

        it("counts_to_a_value_beyond_the_end_in_digits", () => {
            needle.jumpTo(300);
            needle.moveTo(5000);
            frames(MOVE_MS / 2);
            expect(needle.value).toBeCloseTo(300 + 4700 * EASED_HALFWAY);
            frames(MOVE_MS / 2);
            expect([needle.value, needle.place]).toEqual([5000, 1]);
        });

        it("sweeps_to_the_end_and_back", () => {
            needle.sweep();
            const places = frames(2400);
            expect(Math.max(...places)).toBe(1);
            expect(largestStep(places)).toBeLessThan(0.03);
            expect(places.at(-1)).toBe(0);
            expect(needle.isMoving).toBe(false);
        });
    });

    describe("when the end of the dial changes", () => {
        it.each([
            ["wider", 1000, 10_000],
            ["narrower", 10_000, 1000],
        ])("glides_from_its_place_to_a_%s_scale", (_name, before, after) => {
            needle.rescale(before);
            needle.jumpTo(900);
            const start = needle.place;
            needle.rescale(after);
            expect(needle.place).toBe(start);
            const places = [start, ...frames(GLIDE_MS + FRAME_MS)];
            expect(largestStep(places)).toBeLessThan(0.02);
            expect(Math.abs(places[1] - start)).toBeLessThan(0.002);
            expect(needle.place).toBe(900 / after);
            expect(needle.isMoving).toBe(false);
        });

        it("shows_the_whole_value_at_once_when_it_interrupts_a_movement", () => {
            needle.moveTo(900);
            frames(50);
            expect(needle.value).toBeLessThan(900);
            needle.rescale(10_000);
            expect(needle.value).toBe(900);
        });

        it("starts_softly_after_a_long_rest", () => {
            needle.moveTo(900);
            frames(MOVE_MS);
            vi.advanceTimersByTime(5000);
            needle.rescale(10_000);
            expect(largestStep([0.9, ...frames(3 * FRAME_MS)])).toBeLessThan(0.002);
        });

        it("ends_on_a_value_beyond_the_dial", () => {
            needle.jumpTo(5000);
            needle.rescale(100);
            needle.moveTo(104);
            frames(GLIDE_MS + FRAME_MS);
            expect([needle.value, needle.place]).toEqual([104, 1]);
        });

        it("glides_on_a_dial_that_does_not_start_at_zero", () => {
            needle = new Needle(20, 120);
            needle.jumpTo(70);
            needle.rescale(220);
            expect(needle.place).toBe(0.5);
            expect(frames(GLIDE_MS + FRAME_MS).at(-1)).toBe(0.25);
        });

        it("starts_softly_after_a_movement_that_ended_in_one_long_frame", () => {
            needle.moveTo(900);
            frames(FRAME_MS);
            frames(MOVE_MS, MOVE_MS);
            needle.rescale(10_000);
            expect(largestStep([0.9, ...frames(3 * FRAME_MS)])).toBeLessThan(0.002);
        });

        it("stands_still_at_once_when_told_to", () => {
            needle.jumpTo(900);
            needle.rescale(10_000);
            needle.jumpTo(900);
            expect([needle.value, needle.isMoving]).toEqual([900, false]);
        });

        it("goes_on_without_a_break_to_a_reading_during_the_glide", () => {
            needle.jumpTo(900);
            needle.rescale(10_000);
            const first = frames(GLIDE_MS / 2);
            needle.moveTo(1500);
            const second = frames(GLIDE_MS);
            const speedBefore = first.at(-1) - first.at(-2);
            expect(second[0] - first.at(-1)).toBeCloseTo(speedBefore, 2);
            expect(second.at(-1)).toBe(0.15);
        });

        it("goes_on_without_a_break_when_it_changes_again", () => {
            needle.jumpTo(900);
            needle.rescale(10_000);
            const first = frames(GLIDE_MS / 2);
            needle.rescale(1000);
            const second = frames(GLIDE_MS + FRAME_MS);
            expect(largestStep([...first, ...second])).toBeLessThan(0.02);
            expect(needle.place).toBe(0.9);
        });

        it("keeps_to_its_time_while_the_same_value_comes_again", () => {
            needle.jumpTo(900);
            needle.rescale(10_000);
            frames(GLIDE_MS / 2);
            needle.moveTo(900);
            frames(GLIDE_MS / 2 + FRAME_MS);
            expect(needle.isMoving).toBe(false);
        });

        it("turns_round_softly_out_of_a_quick_movement", () => {
            needle.moveTo(900);
            const rising = frames(50);
            needle.rescale(10_000);
            needle.moveTo(300);
            const turning = frames(GLIDE_MS + FRAME_MS);
            expect(Math.max(...turning) - rising.at(-1)).toBeLessThan(15 / 270 + 0.001);
            expect(largestStep(turning)).toBeLessThan(0.02);
            expect(turning.at(-1)).toBe(0.03);
        });

        it("goes_on_from_its_place_after_a_pause_in_the_frames", () => {
            needle.jumpTo(900);
            needle.rescale(10_000);
            const before = frames(200).at(-1);
            vi.advanceTimersByTime(60_000);
            needle.moveTo(950);
            const after = frames(GLIDE_MS + FRAME_MS);
            expect(Math.abs(after[0] - before)).toBeLessThan(0.09);
            expect(after.at(-1)).toBe(0.095);
        });

        it("does_not_leap_when_the_frames_pause_more_than_once", () => {
            needle.jumpTo(900);
            needle.rescale(10_000);
            const places = [...frames(200), ...frames(60_000, 60_000), ...frames(50)];
            places.push(...frames(1000, 1000), ...frames(GLIDE_MS));
            expect(largestStep(places)).toBeLessThan(0.09);
            expect(places.at(-1)).toBe(0.09);
        });

        it.each([20, 10, 5, 3])("keeps_up_with_the_readings_at_%s_frames_a_second", (rate) => {
            needle.jumpTo(300);
            needle.rescale(10_000);
            needle.rescale(1000);
            const readings = [700, 200, 800, 100, 950, 300];
            const reached = readings.map((reading) => {
                needle.moveTo(reading);
                return frames(1000, 1000 / rate).at(-1) * 1000;
            });
            reached.slice(2).forEach((at, i) => expect(at).toBeCloseTo(readings[i + 2]));
        });

        it("moves_quickly_again_after_the_glide", () => {
            needle.jumpTo(900);
            needle.rescale(10_000);
            frames(GLIDE_MS + FRAME_MS);
            needle.moveTo(5000);
            frames(MOVE_MS);
            expect(needle.place).toBe(0.5);
        });
    });
});
