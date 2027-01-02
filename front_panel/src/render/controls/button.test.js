import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Button, PRESS_DELAY_MS } from "./button.js";

describe("Button", () => {
    let button;
    let pressed;

    beforeEach(() => {
        vi.useFakeTimers();
        pressed = [];
        button = new Button(0, null, null, null, { setText: () => {} });
        button.setDefault(() => pressed.push("default"), "default");
    });
    afterEach(() => vi.useRealTimers());

    it("runs_its_action_after_the_press_delay", () => {
        button.press();
        vi.advanceTimersByTime(PRESS_DELAY_MS - 1);
        expect(pressed).toEqual([]);
        vi.advanceTimersByTime(1);
        expect(pressed).toEqual(["default"]);
    });

    it("drops_a_waiting_press_when_it_gets_another_function", () => {
        button.press();
        button.assign(() => pressed.push("other"), "other");
        vi.advanceTimersByTime(PRESS_DELAY_MS);
        expect(pressed).toEqual([]);
    });

    it("drops_a_waiting_press_when_it_returns_to_its_default", () => {
        button.assign(() => pressed.push("other"), "other");
        button.press();
        button.resetToDefault();
        vi.advanceTimersByTime(PRESS_DELAY_MS);
        expect(pressed).toEqual([]);
    });

    it("can_take_another_function_from_its_own_action", () => {
        button.assign(() => button.assign(() => pressed.push("second"), "second"), "first");
        button.press();
        vi.advanceTimersByTime(PRESS_DELAY_MS);
        button.press();
        vi.advanceTimersByTime(PRESS_DELAY_MS);
        expect(pressed).toEqual(["second"]);
    });
});
