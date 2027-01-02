// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeCanvas } from "../../../test/fake_canvas.js";
import { DecoGauge } from "./deco_gauge.js";

const ANIM_MS = 600;

describe("DecoGauge", () => {
    let root;
    let gauge;

    beforeEach(() => {
        vi.useFakeTimers({
            toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance", "setTimeout"],
        });
        fakeCanvas();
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
});
