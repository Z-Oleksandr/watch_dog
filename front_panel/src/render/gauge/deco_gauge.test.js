// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeCanvas } from "../../../test/fake_canvas.js";
import { DecoGauge } from "./deco_gauge.js";

const ANIM_MS = 600;
const DIAL_START = 0.75 * Math.PI;
const DIAL_END = DIAL_START + 1.5 * Math.PI;

describe("DecoGauge", () => {
    let root;
    let gauge;
    let canvas;

    beforeEach(() => {
        vi.useFakeTimers({
            toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance", "setTimeout"],
        });
        canvas = fakeCanvas();
        root = document.createElement("div");
    });

    afterEach(() => {
        gauge.destroy();
        vi.useRealTimers();
    });

    function make(opts) {
        gauge = new DecoGauge(root, opts);
        return gauge;
    }

    const needleAngle = () => canvas.rotations.at(-1);

    function stepTo(elapsed) {
        gauge.step(performance.now() + elapsed);
    }

    it("does_not_move_the_needle_back_for_a_frame_from_before_the_start", () => {
        make({ max: 1000 }).set(300);
        stepTo(ANIM_MS);
        gauge.set(900);
        stepTo(-15);
        expect(gauge.value).toBe(300);
    });

    it("shows_a_value_beyond_its_end_while_the_needle_stays_on_the_dial", () => {
        make({ max: 100, unit: "%" }).set(104);
        stepTo(ANIM_MS);
        expect(canvas.texts.at(-1)).toBe("104 %");
        expect(needleAngle()).toBeCloseTo(DIAL_END);
        expect(root.getAttribute("aria-valuenow")).toBe("100");
        expect(root.getAttribute("aria-valuetext")).toBe("104 %");
        gauge.set(60);
        expect(root.hasAttribute("aria-valuetext")).toBe(false);
    });

    it("moves_the_needle_no_faster_to_a_value_beyond_its_end", () => {
        make({ max: 1000 });
        const anglesTo = (value) => {
            gauge.set(300);
            stepTo(ANIM_MS);
            gauge.set(value);
            return [50, 150, 300, ANIM_MS].map((elapsed) => {
                stepTo(elapsed);
                return needleAngle();
            });
        };
        expect(anglesTo(5000)).toEqual(anglesTo(1000));
    });

    it("leaves_the_end_at_once_after_a_value_beyond_it", () => {
        make({ max: 1000 }).set(5000);
        stepTo(ANIM_MS);
        const atEnd = needleAngle();
        gauge.set(500);
        stepTo(20);
        expect(atEnd - needleAngle()).toBeGreaterThan(0.1);
    });

    it("shows_a_value_below_its_start_while_the_needle_stays_on_the_dial", () => {
        make({ max: 100 }).set(-5);
        stepTo(ANIM_MS);
        expect(canvas.texts.at(-1)).toBe("-5");
        expect(needleAngle()).toBeCloseTo(DIAL_START);
        expect(root.getAttribute("aria-valuenow")).toBe("0");
    });
});
