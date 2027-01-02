// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeCanvas } from "../../../test/fake_canvas.js";
import { activeCount } from "./animator.js";
import { DecoGauge } from "./deco_gauge.js";
import { angleAt } from "./face.js";

const ANIM_MS = 600;
const GLIDE_MS = 900;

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

    it("ends_on_the_exact_value", () => {
        make({ max: 1000 }).set(37.3);
        stepTo(ANIM_MS);
        expect(gauge.value).toBe(37.3);
    });

    it("asks_for_no_more_frames_once_the_needle_stands", () => {
        make({ max: 1000 }).set(37.3);
        const whileMoving = activeCount();
        stepTo(ANIM_MS);
        expect([whileMoving, activeCount()]).toEqual([1, 0]);
    });

    it("redraws_a_reading_above_the_hub_when_only_its_light_changes", () => {
        make({ max: 100 }).setAuxReading({ text: "AC", alert: false });
        canvas.texts.length = 0;
        gauge.setAuxReading({ text: "AC", alert: false, isLit: true });
        expect(canvas.texts).toContain("AC");
    });

    it("announces_the_value_as_the_readout_words_it", () => {
        make({ max: 1000, format: (v) => v.toFixed(1) }).set(0.24);
        expect(root.getAttribute("aria-valuenow")).toBe("0.2");
    });

    it("rests_the_needle_and_announces_nothing_without_a_reading", () => {
        make({ max: 100 }).set(60);
        stepTo(ANIM_MS);
        gauge.set(null);
        stepTo(ANIM_MS);
        expect(gauge.value).toBe(0);
        expect(root.hasAttribute("aria-valuenow")).toBe(false);
        expect(canvas.texts.at(-1)).toBe("--");
    });

    it("shows_a_changed_unit_at_once", () => {
        make({ max: 100, unit: "%" }).set(60);
        stepTo(ANIM_MS);
        gauge.setUnit("% +");
        expect(canvas.texts.at(-1)).toBe("60 % +");
    });

    it("shows_a_value_beyond_its_end_while_the_needle_stays_on_the_dial", () => {
        make({ max: 100, unit: "%" }).set(104);
        stepTo(ANIM_MS);
        expect(canvas.texts.at(-1)).toBe("104 %");
        expect(needleAngle()).toBeCloseTo(angleAt(1));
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
        expect(needleAngle()).toBeCloseTo(angleAt(0));
        expect(root.getAttribute("aria-valuenow")).toBe("0");
    });

    describe("when the scale changes", () => {
        /** Draws the frames of a whole glide. */
        function finishGlide() {
            for (let passed = 0; passed <= GLIDE_MS; passed += 50) {
                vi.advanceTimersByTime(50);
                gauge.step(performance.now());
            }
        }

        function standAt(value, max) {
            make({ max }).set(value);
            stepTo(ANIM_MS);
        }

        it("glides_and_shows_the_value_and_not_what_the_needle_passes", () => {
            standAt(500, 10_000);
            gauge.setMax(1000);
            gauge.set(300);
            stepTo(0);
            expect(needleAngle()).toBeCloseTo(angleAt(0.05));
            expect(canvas.texts.at(-1)).toBe("300");
            finishGlide();
            expect(needleAngle()).toBeCloseTo(angleAt(0.3));
        });

        it("draws_the_numerals_of_the_new_scale", () => {
            standAt(500, 10_000);
            canvas.texts.length = 0;
            gauge.setMax(1000);
            expect(canvas.texts).toEqual(["0", "250", "500", "750", "1000"]);
        });

        it("announces_the_new_end", () => {
            standAt(1050, 1000);
            gauge.setMax(10_000);
            expect(root.getAttribute("aria-valuemax")).toBe("10000");
            expect(root.getAttribute("aria-valuenow")).toBe("1050");
            expect(root.hasAttribute("aria-valuetext")).toBe(false);
        });

        it("shows_the_value_at_once_with_reduced_motion", () => {
            vi.stubGlobal("matchMedia", () => ({ matches: true }));
            make({ max: 10_000 }).set(500);
            gauge.setMax(1000);
            expect(gauge.value).toBe(500);
            expect(canvas.texts.at(-1)).toBe("500");
            expect(needleAngle()).toBeCloseTo(angleAt(0.5));
            vi.unstubAllGlobals();
        });

        it("reads_off_the_needle_again_afterwards", () => {
            standAt(500, 10_000);
            gauge.setMax(1000);
            finishGlide();
            gauge.set(0);
            stepTo(ANIM_MS / 2);
            expect(canvas.texts.at(-1)).toBe(String(Math.round(gauge.value)));
            expect(gauge.value).toBeGreaterThan(0);
        });
    });
});
