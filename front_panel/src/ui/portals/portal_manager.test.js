// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeScrollLayout } from "../../../test/fake_scroll_layout.js";
import { PortalManager } from "./portal_manager.js";

const AREA = { width: 1440, height: 800 };
const MOUSE = 1;
const FINGER = 2;

const logLine = (second, text) =>
    `2027-01-01T10:00:${String(second).padStart(2, "0")}.000000000Z ${text}`;

describe("container windows", () => {
    let manager;
    let onClosed;
    let area;
    let observers;

    beforeEach(() => {
        vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
        area = { ...AREA };
        vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => area.width);
        vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
            () => area.height
        );
        observers = [];
        vi.stubGlobal(
            "ResizeObserver",
            class {
                constructor(callback) {
                    this.notify = callback;
                    this.observe = vi.fn();
                    this.disconnect = vi.fn();
                    observers.push(this);
                }
            }
        );
        onClosed = vi.fn();
        manager = new PortalManager({ onClosed });
    });

    afterEach(() => {
        manager.closeAll();
        vi.unstubAllGlobals();
        vi.useRealTimers();
    });

    const open = (channel, name = `container-${channel}`) => manager.open(channel, name);
    const rect = ({ root }) =>
        ["left", "top", "width", "height"].map((side) => parseFloat(root.style[side]));
    const press = (element, type, init = {}) =>
        element.dispatchEvent(
            new PointerEvent(type, {
                bubbles: true,
                pointerId: MOUSE,
                button: 0,
                buttons: 1,
                ...init,
            })
        );
    const resizeArea = (width, height) => {
        area = { width, height };
        observers.at(-1).notify();
    };
    const logOf = ({ root }) => root.querySelector(".log-container");
    const settle = () => vi.advanceTimersByTime(100);

    /** Drags `element` by a distance and lets go. */
    function drag(element, dx, dy) {
        press(element, "pointerdown", { clientX: 500, clientY: 500 });
        press(document, "pointermove", { clientX: 500 + dx, clientY: 500 + dy });
        press(document, "pointerup");
    }

    describe("moving and resizing", () => {
        it("moves_by_the_header", () => {
            const portal = open(1);
            drag(portal.header, 50, -20);
            expect(rect(portal)).toEqual([150, 80, 432, 320]);
        });

        it("does_not_move_by_another_mouse_button", () => {
            const portal = open(1);
            press(portal.header, "pointerdown", { button: 2, buttons: 2 });
            press(document, "pointermove", { buttons: 2, clientX: 50, clientY: 50 });
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
        });

        it("does_not_move_by_the_buttons_in_the_header", () => {
            const portal = open(1);
            drag(portal.minButton, 50, -20);
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
        });

        it.each([
            ["rightEdge", [100, 100, 482, 320]],
            ["bottomEdge", [100, 100, 432, 350]],
            ["grip", [100, 100, 482, 350]],
        ])("changes_only_the_sides_of_the_%s", (handle, expected) => {
            const portal = open(1);
            drag(portal[handle], 50, 30);
            expect(rect(portal)).toEqual(expected);
        });

        it("ignores_a_second_pointer", () => {
            const portal = open(1);
            press(portal.header, "pointerdown", { clientX: 0, clientY: 0 });
            press(portal.grip, "pointerdown", { pointerId: FINGER, clientX: 0, clientY: 0 });
            press(document, "pointermove", { pointerId: FINGER, clientX: 90, clientY: 90 });
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
            press(document, "pointerup", { pointerId: FINGER });
            press(document, "pointermove", { clientX: 10, clientY: 10 });
            expect(rect(portal)).toEqual([110, 110, 432, 320]);
        });

        it.each(["pointerup", "pointercancel"])("ends_with_%s", (type) => {
            const portal = open(1);
            press(portal.header, "pointerdown", { clientX: 0, clientY: 0 });
            press(document, type);
            press(document, "pointermove", { clientX: 90, clientY: 90 });
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
        });

        it.each([
            ["header", false],
            ["rightEdge", false],
            ["bottomEdge", false],
            ["minButton", true],
            ["grip", true],
        ])("lets_the_browser_act_on_a_press_of_the_%s: %s", (part, isAllowed) => {
            const portal = open(1);
            const event = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
            press(portal[part], "pointerdown");
            portal[part].dispatchEvent(event);
            expect(event.defaultPrevented).toBe(!isAllowed);
        });

        it.each([
            ["no_button", 0],
            ["only_another_button", 2],
        ])("ends_when_%s_is_down_any_more", (_name, buttons) => {
            const portal = open(1);
            press(portal.header, "pointerdown", { clientX: 0, clientY: 0 });
            press(document, "pointermove", { clientX: 90, clientY: 90, buttons });
            press(document, "pointermove", { clientX: 90, clientY: 90 });
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
        });

        it("focuses_the_grip_on_a_click_for_the_arrow_keys", () => {
            const portal = open(1);
            portal.grip.click();
            expect(document.activeElement).toBe(portal.grip);
        });

        it("resizes_by_the_arrow_keys_on_the_grip", () => {
            const portal = open(1);
            for (const key of ["ArrowRight", "ArrowDown", "ArrowDown", "Enter"]) {
                const event = new KeyboardEvent("keydown", {
                    key,
                    bubbles: true,
                    cancelable: true,
                });
                portal.grip.dispatchEvent(event);
                expect(event.defaultPrevented).toBe(key !== "Enter");
            }
            expect(rect(portal)).toEqual([100, 100, 452, 360]);
        });

        it("keeps_room_for_the_larger_targets_with_touch", () => {
            vi.stubGlobal("matchMedia", (query) => ({
                matches: query === "(any-pointer: coarse)",
            }));
            const portal = open(1);
            drag(portal.grip, -1000, -1000);
            expect(rect(portal)).toEqual([100, 100, 240, 185]);
        });

        it("stops_listening_when_closed_during_a_move", () => {
            const portal = open(1);
            press(portal.header, "pointerdown", { clientX: 0, clientY: 0 });
            manager.close(1);
            press(document, "pointermove", { clientX: 90, clientY: 90 });
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
        });
    });

    describe("when the area changes", () => {
        it("keeps_a_window_reachable_and_returns_it_when_there_is_room_again", () => {
            const portal = open(1);
            drag(portal.header, 2000, 0);
            resizeArea(800, 600);
            const small = rect(portal);
            resizeArea(AREA.width, AREA.height);
            expect([small, rect(portal)]).toEqual([
                [368, 100, 432, 320],
                [1008, 100, 432, 320],
            ]);
        });

        it("starts_a_gesture_from_the_rectangle_on_screen", () => {
            const portal = open(1);
            drag(portal.header, 2000, 0);
            resizeArea(800, 600);
            drag(portal.header, -10, 0);
            expect(rect(portal)).toEqual([358, 100, 432, 320]);
        });

        it("keeps_the_wanted_size_of_the_sides_a_gesture_did_not_touch", () => {
            const portal = open(1);
            resizeArea(1440, 250);
            drag(portal.rightEdge, 50, 0);
            resizeArea(AREA.width, AREA.height);
            expect(rect(portal)).toEqual([100, 100, 482, 320]);
        });

        it("arranges_minimized_windows_anew", () => {
            const portals = [open(1), open(2)];
            portals.forEach((portal) => portal.minButton.click());
            resizeArea(390, 844);
            expect(portals.map((portal) => rect(portal).slice(0, 2))).toEqual([
                [4, 792],
                [4, 740],
            ]);
        });
    });

    describe("the reading place", () => {
        const LINE_PX = 20;
        const WRAPPED_BELOW_PX = 450;
        let portal;

        beforeEach(() => {
            portal = open(1);
            fakeScrollLayout(logOf(portal), {
                height: 100,
                heightOf: () => (rect(portal)[2] < WRAPPED_BELOW_PX ? 2 * LINE_PX : LINE_PX),
                isHidden: () => portal.hidden,
            });
            for (let second = 0; second < 30; second++) {
                portal.addLine(logLine(second, `line ${second}`));
            }
            settle();
            logOf(portal).scrollTop = 10 * 2 * LINE_PX;
        });

        it("stays_while_the_window_is_widened", () => {
            drag(portal.rightEdge, 100, 0);
            expect(logOf(portal).scrollTop).toBe(10 * LINE_PX);
        });

        it("stays_when_the_arrow_keys_widen_the_window", () => {
            const key = new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true });
            portal.grip.dispatchEvent(key);
            expect(logOf(portal).scrollTop).toBe(10 * LINE_PX);
        });

        it("stays_when_the_area_makes_the_window_narrower", () => {
            drag(portal.rightEdge, 100, 0);
            resizeArea(400, 800);
            expect(logOf(portal).scrollTop).toBe(10 * 2 * LINE_PX);
        });

        it("comes_back_after_minimizing", () => {
            portal.minButton.click();
            logOf(portal).scrollTop = 0;
            portal.minButton.click();
            expect(logOf(portal).scrollTop).toBe(10 * 2 * LINE_PX);
        });
    });

    describe("several windows", () => {
        const order = () =>
            [...document.querySelectorAll(".portal")]
                .sort((a, b) => a.style.zIndex - b.style.zIndex)
                .map((root) => root.id);

        it("opens_each_one_shifted_and_in_front", () => {
            const places = [open(1), open(2)].map((portal) => rect(portal).slice(0, 2));
            expect(places).toEqual([
                [100, 100],
                [128, 128],
            ]);
            expect(order()).toEqual(["portal1", "portal2"]);
        });

        it("reuses_the_place_of_a_closed_window", () => {
            open(1);
            open(2);
            manager.close(1);
            expect(rect(open(3)).slice(0, 2)).toEqual([100, 100]);
            expect(order()).toEqual(["portal2", "portal3"]);
            expect(open(3).root.style.zIndex).toBe("2");
        });

        it.each([
            ["pressed", (portal) => press(logOf(portal), "pointerdown")],
            ["focused", (portal) => logOf(portal).focus()],
        ])("raises_a_%s_window_without_moving_it_in_the_document", (_name, activate) => {
            const [first] = [open(1), open(2)];
            activate(first);
            expect(order()).toEqual(["portal2", "portal1"]);
            expect(document.querySelector(".portal").id).toBe("portal1");
        });

        it("does_not_raise_a_window_for_a_new_line", () => {
            open(1);
            open(2);
            open(1).addLine(logLine(1, "hello"));
            expect(order()).toEqual(["portal1", "portal2"]);
        });
    });

    describe("minimizing", () => {
        it("brings_size_and_place_back", () => {
            const portal = open(1);
            drag(portal.grip, 50, 30);
            portal.minButton.click();
            const label = portal.minButton.getAttribute("aria-label");
            portal.minButton.click();
            expect([label, portal.hidden]).toEqual(["Restore", false]);
            expect(rect(portal)).toEqual([100, 100, 482, 350]);
        });

        it("does_not_move_while_minimized", () => {
            const portal = open(1);
            portal.minButton.click();
            drag(portal.header, 50, -20);
            portal.minButton.click();
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
        });

        it("ends_a_running_move", () => {
            const portal = open(1);
            press(portal.header, "pointerdown", { clientX: 0, clientY: 0 });
            portal.minButton.click();
            portal.minButton.click();
            press(document, "pointermove", { clientX: 90, clientY: 90 });
            expect(rect(portal)).toEqual([100, 100, 432, 320]);
        });

        it("moves_the_others_up_when_one_is_closed", () => {
            const portals = [open(1), open(2)];
            portals.forEach((portal) => portal.minButton.click());
            manager.close(1);
            expect(rect(portals[1])[0]).toBe(4);
        });
    });

    describe("when a container is selected again", () => {
        const text = (portal) => [...logOf(portal).children].map((line) => line.textContent);

        function openWithLines() {
            const portal = open(1);
            portal.addLine(logLine(1, "one"));
            portal.addLine(logLine(2, "two"));
            settle();
            return portal;
        }

        it("restores_the_window_and_brings_it_forward", () => {
            const portal = openWithLines();
            open(2);
            portal.minButton.click();
            manager.show(1);
            expect(portal.hidden).toBe(false);
            expect(Number(portal.root.style.zIndex)).toBe(2);
        });

        it("starts_over_when_the_engine_sends_the_last_lines_again", () => {
            const portal = openWithLines();
            manager.show(1);
            [logLine(1, "one"), logLine(2, "two"), logLine(3, "three")].forEach((line) =>
                portal.addLine(line)
            );
            settle();
            expect(text(portal).map((line) => line.split("=> ")[1])).toEqual([
                "one",
                "two",
                "three",
            ]);
        });

        it("goes_on_when_the_stream_was_still_running", () => {
            const portal = openWithLines();
            manager.show(1);
            portal.addLine(logLine(4, "four"));
            portal.addLine(logLine(3, "three, late from another output"));
            settle();
            expect(text(portal)).toHaveLength(4);
        });
    });

    it("leaves_out_the_colour_codes_of_a_line", () => {
        const portal = open(1);
        portal.addLine(logLine(1, "\u001b[31mfailed\u001b[0m"));
        expect(logOf(portal).textContent).toMatch(/=> failed$/);
    });

    it("writes_nothing_after_it_was_closed", () => {
        const portal = open(1);
        portal.addLine(logLine(1, "one"));
        portal.addLine(logLine(2, "two"));
        manager.close(1);
        expect(vi.getTimerCount()).toBe(0);
    });

    it("tells_the_owner_when_a_window_is_closed", () => {
        open(1).closeButton.click();
        expect(onClosed).toHaveBeenCalledWith(1);
    });

    it("leaves_nothing_behind_after_the_last_window", () => {
        open(1);
        open(2);
        manager.closeAll();
        expect(document.querySelector(".portal-layer")).toBeNull();
        expect(observers[0].disconnect).toHaveBeenCalled();
    });
});
