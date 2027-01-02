import { describe, expect, it } from "vitest";

import { NeedleGlide } from "./needle_glide.js";

const GLIDE_MS = 900;
const TOP_SPEED = 1.5 / GLIDE_MS;
const MAX_SWING = 15 / 270;
const FRAME_MS = 10;

/** Places of a needle, one per frame, from the first frame until it rests. */
function run(glide) {
    const places = [];
    while (!glide.isDone) {
        places.push(glide.advance(FRAME_MS));
    }
    return places;
}

const steps = (places) => places.slice(1).map((place, i) => place - places[i]);

describe("NeedleGlide", () => {
    it.each([
        [1, 0.1],
        [0.1, 1],
    ])("starts_and_ends_softly_from_%s_to_%s", (from, target) => {
        const places = [from, ...run(new NeedleGlide(from, 0, target))];
        const sizes = steps(places).map(Math.abs);
        expect(places).toHaveLength(GLIDE_MS / FRAME_MS + 1);
        expect(places.at(-1)).toBe(target);
        expect(sizes[0]).toBeLessThan(0.001);
        expect(sizes.at(-1)).toBeLessThan(0.001);
        expect(Math.max(...sizes)).toBeLessThanOrEqual(TOP_SPEED * FRAME_MS);
    });

    it.each([0.2, 0.6, 1])("takes_up_the_speed_of_the_needle_towards_%s", (target) => {
        const glide = new NeedleGlide(0.4, TOP_SPEED / 2, target);
        expect(glide.advance(1) - 0.4).toBeCloseTo(TOP_SPEED / 2, 4);
    });

    it.each([0.41, 0.45, 0.6, 1])("never_runs_past_a_target_at_%s", (target) => {
        const places = run(new NeedleGlide(0.4, TOP_SPEED, target));
        steps(places).forEach((step) => expect(step).toBeGreaterThanOrEqual(0));
        expect(places.at(-1)).toBe(target);
    });

    it.each([0.55, 0.4, 0.03])("turns_round_within_15_degrees_for_a_target_at_%s", (target) => {
        const places = run(new NeedleGlide(0.6, TOP_SPEED * 3, target));
        expect(Math.max(...places) - 0.6).toBeLessThanOrEqual(MAX_SWING + 1e-9);
        expect(places.at(-1)).toBe(target);
    });

    it("stays_on_the_dial_when_it_turns_round_at_its_end", () => {
        const places = run(new NeedleGlide(0.99, TOP_SPEED, 0.2));
        expect(Math.max(...places)).toBe(1);
    });
});
