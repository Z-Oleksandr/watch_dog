import { describe, expect, it, vi } from "vitest";

import { drawAuxReading } from "./drawing.js";
import { getTheme } from "../../util/theme.js";

const SIZE = 200;
const CENTRE = SIZE / 2;

/** Draws a reading and returns the colour of its letters and whether a halo lies behind them. */
function drawn(reading) {
    let letters = null;
    const light = { addColorStop: vi.fn() };
    const ctx = {
        save: vi.fn(),
        restore: vi.fn(),
        translate: vi.fn(),
        scale: vi.fn(),
        beginPath: vi.fn(),
        arc: vi.fn(),
        fill: vi.fn(),
        createRadialGradient: vi.fn(() => light),
        fillText: vi.fn(() => {
            letters = ctx.fillStyle;
        }),
    };
    drawAuxReading(ctx, CENTRE, CENTRE, SIZE, {
        text: "AC",
        alert: false,
        isLit: false,
        ...reading,
    });
    return { letters, hasHalo: ctx.fill.mock.calls.length > 0 };
}

describe("drawAuxReading", () => {
    it("lights_a_sign_from_behind", () => {
        expect(drawn({ isLit: true })).toEqual({ letters: getTheme().lamp, hasHalo: true });
    });

    it("leaves_other_readings_unlit", () => {
        expect(drawn({})).toEqual({ letters: getTheme().cream, hasHalo: false });
        expect(drawn({ alert: true })).toEqual({ letters: getTheme().ruby, hasHalo: false });
    });
});
