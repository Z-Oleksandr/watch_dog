// @vitest-environment jsdom
import { describe, expect, it } from "vitest";

import { fakeCanvas } from "../../../test/fake_canvas.js";
import { angleAt, angleFor, drawFace, labelText } from "./face.js";

const DIAL_START = 0.75 * Math.PI;
const DIAL_SWEEP = 1.5 * Math.PI;

describe("labelText", () => {
    it("tracks_letters_with_hair_spaces_not_ordinary_spaces", () => {
        expect(labelText("Disk")).toBe("D\u200A\u200AI\u200A\u200AS\u200A\u200AK");
    });
});

describe("angleFor", () => {
    it("places_values_in_proportion", () => {
        expect(angleFor({ min: 0, max: 80 }, 20)).toBeCloseTo(DIAL_START + 0.25 * DIAL_SWEEP);
    });
});

describe("angleAt", () => {
    it("goes_from_the_lower_left_three_quarters_round", () => {
        expect([angleAt(0), angleAt(1)]).toEqual([DIAL_START, DIAL_START + DIAL_SWEEP]);
    });
});

describe("drawFace", () => {
    const DIAL = {
        label: "",
        min: 0,
        max: 100,
        majorTicks: 3,
        zones: [],
        minorPerMajor: 4,
        format: (v) => v.toFixed(1),
    };

    function numerals(opts) {
        const { texts } = fakeCanvas();
        drawFace(document.createElement("canvas"), { ...DIAL, ...opts });
        return texts;
    }

    it("words_the_numerals_with_their_own_format", () => {
        expect(numerals({ formatTick: (v) => `${Math.round(v)}` })).toEqual(["0", "50", "100"]);
    });

    it("words_the_numerals_like_the_readout_without_one", () => {
        expect(numerals({ formatTick: null })).toEqual(["0.0", "50.0", "100.0"]);
    });

    describe("the dashes beside the label", () => {
        const SIZE = 200;
        const RING_RADIUS = 0.44 * SIZE;
        const LABEL_Y = SIZE / 2 + 0.345 * SIZE;

        function dashEnds(textWidth) {
            const { lineEnds } = fakeCanvas({ textWidth });
            const canvas = Object.assign(document.createElement("canvas"), {
                width: SIZE,
                height: SIZE,
            });
            drawFace(canvas, { ...DIAL, label: "Battery" });
            return lineEnds.filter(([, y]) => y === LABEL_Y);
        }

        it("end_inside_the_ring", () => {
            const ends = dashEnds(70);
            expect(ends).toHaveLength(2);
            for (const [x, y] of ends) {
                expect(Math.hypot(x - SIZE / 2, y - SIZE / 2)).toBeLessThan(RING_RADIUS);
            }
        });

        it("are_left_out_beside_a_label_that_leaves_them_no_room", () => {
            expect(dashEnds(80)).toEqual([]);
        });
    });
});
