import { describe, expect, it } from "vitest";

import { RESHAPE, fitInto, minimizedRect, startRect } from "./portal_geometry.js";

const DESKTOP = { width: 1440, height: 800 };
const PHONE = { width: 390, height: 844 };
const MIN = { width: 240, height: 140 };

describe("startRect", () => {
    it.each([
        ["desktop", DESKTOP, 432, 320],
        ["large", { width: 1920, height: 1080 }, 576, 400],
        ["low", { width: 1200, height: 400 }, 360, 240],
        ["phone", PHONE, 360, 337.6],
        ["tiny", { width: 300, height: 200 }, 284, 184],
    ])("is_usable_on_a_%s_screen", (_name, area, width, height) => {
        expect(startRect(area, 0)).toMatchObject({ width, height });
    });

    it("keeps_the_frame_inside_a_narrow_or_low_area", () => {
        expect(startRect(PHONE, 1)).toMatchObject({ left: 22, top: 128 });
        expect(startRect({ width: 1200, height: 300 }, 0)).toMatchObject({ left: 100, top: 52 });
    });

    it("shifts_further_windows_and_starts_over_after_six", () => {
        const lefts = [0, 1, 5, 6].map((step) => startRect(DESKTOP, step).left);
        expect(lefts).toEqual([100, 128, 240, 100]);
    });
});

describe("fitInto", () => {
    it("moves_a_window_back_into_a_smaller_area", () => {
        const wanted = { left: 1008, top: 480, width: 432, height: 320 };
        expect(fitInto(wanted, { width: 800, height: 600 }, MIN)).toEqual({
            left: 368,
            top: 280,
            width: 432,
            height: 320,
        });
    });

    it("shrinks_a_window_that_is_larger_than_the_area", () => {
        const wanted = { left: 50, top: 50, width: 900, height: 700 };
        expect(fitInto(wanted, { width: 800, height: 600 }, MIN)).toEqual({
            left: 0,
            top: 0,
            width: 800,
            height: 600,
        });
    });

    it("lets_the_area_win_over_the_minimum_size", () => {
        const fitted = fitInto({ left: 0, top: 0, width: 240, height: 140 }, PHONE, {
            width: 500,
            height: 140,
        });
        expect(fitted.width).toBe(PHONE.width);
    });
});

describe("RESHAPE", () => {
    const shown = { left: 100, top: 100, width: 400, height: 300 };
    const reshape = (name, dx, dy) => RESHAPE[name](shown, dx, dy, DESKTOP, MIN);

    it("keeps_a_moved_window_inside_the_area", () => {
        expect(reshape("move", -500, 30)).toEqual({ left: 0, top: 130 });
        expect(reshape("move", 5000, 5000)).toEqual({ left: 1040, top: 500 });
    });

    it.each([
        ["right", { left: 100, width: 450 }],
        ["bottom", { top: 100, height: 320 }],
        ["corner", { left: 100, width: 450, top: 100, height: 320 }],
    ])("touches_only_its_own_sides_at_the_%s", (name, expected) => {
        expect(reshape(name, 50, 20)).toEqual(expected);
    });

    it("stops_at_the_minimum_and_at_the_edge_of_the_area", () => {
        expect(reshape("corner", -1000, -1000)).toMatchObject(MIN);
        expect(reshape("corner", 5000, 5000)).toMatchObject({ width: 1340, height: 700 });
    });
});

describe("minimizedRect", () => {
    it("puts_windows_side_by_side_and_then_in_a_row_above", () => {
        const places = [0, 1, 4, 5].map((slot) => minimizedRect(slot, DESKTOP));
        expect(places.map(({ left, top }) => [left, top])).toEqual([
            [4, 748],
            [254, 748],
            [1004, 748],
            [4, 696],
        ]);
    });

    it("stacks_them_on_a_phone", () => {
        const places = [0, 1, 2].map((slot) => minimizedRect(slot, PHONE));
        expect(places.map(({ left, top }) => [left, top])).toEqual([
            [4, 792],
            [4, 740],
            [4, 688],
        ]);
    });
});
