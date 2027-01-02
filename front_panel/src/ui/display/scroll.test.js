// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";

import { attachDisplayScroll } from "./scroll.js";

describe("attachDisplayScroll", () => {
    let root;
    let display;
    let isActive;

    function wheel(deltaY) {
        const event = new WheelEvent("wheel", { deltaY, cancelable: true });
        root.dispatchEvent(event);
        return event;
    }

    function swipe(fromY, toY) {
        const touch = (type, clientY) =>
            Object.assign(new Event(type, { cancelable: true }), { touches: [{ clientY }] });
        const move = touch("touchmove", toY);
        root.dispatchEvent(touch("touchstart", fromY));
        root.dispatchEvent(move);
        return move;
    }

    beforeEach(() => {
        root = document.createElement("section");
        display = { rowHeight: 20, scrollUp: vi.fn(), scrollDown: vi.fn() };
        isActive = true;
        attachDisplayScroll(root, display, { isActive: () => isActive });
    });

    it("turns_the_wheel_into_lines", () => {
        expect(wheel(56).defaultPrevented).toBe(true);
        expect(display.scrollDown).toHaveBeenCalledTimes(2);
    });

    it("scrolls_once_the_row_height_is_known", () => {
        display.rowHeight = NaN;
        wheel(20);
        expect(display.scrollDown).not.toHaveBeenCalled();
        display.rowHeight = 20;
        wheel(36);
        expect(display.scrollDown).toHaveBeenCalledTimes(2);
    });

    it("turns_a_swipe_into_lines", () => {
        expect(swipe(100, 44).defaultPrevented).toBe(true);
        expect(display.scrollDown).toHaveBeenCalledTimes(2);
    });

    it("leaves_scrolling_to_the_browser_while_the_lines_are_covered", () => {
        isActive = false;
        expect(wheel(56).defaultPrevented).toBe(false);
        expect(swipe(100, 44).defaultPrevented).toBe(false);
        expect(display.scrollDown).not.toHaveBeenCalled();
    });
});
