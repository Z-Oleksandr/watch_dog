// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LineBuffer, BUFFER_LIMIT } from "./buffer.js";
import { Display } from "./display.js";

function rows(display) {
    return [...display["_root"].querySelectorAll("p")].map((p) => p.textContent);
}

describe("LineBuffer", () => {
    it("caps_at_the_limit_and_keeps_the_newest", () => {
        const buffer = new LineBuffer(3);
        for (let i = 0; i < BUFFER_LIMIT + 5; i++) {
            buffer.addLine(`l${i}`);
        }
        expect(buffer.length).toBe(BUFFER_LIMIT);
    });

    it("scrolls_up_and_back_to_the_tail", () => {
        const buffer = new LineBuffer(2);
        ["a", "b", "c", "d"].forEach((l) => buffer.addLine(l));
        expect(buffer.oneUp()).toBe(true);
        expect(buffer.visible()).toEqual(["b", "c"]);
        expect(buffer.isScrolling).toBe(true);
        buffer.oneUp();
        expect(buffer.visible()).toEqual(["a", "b"]);
        expect(buffer.oneUp()).toBe(false);
        buffer.backToTail();
        expect(buffer.visible()).toEqual(["c", "d"]);
        expect(buffer.isScrolling).toBe(false);
        expect(buffer.oneDown()).toBe(false);
    });

    it("keeps_the_bottom_line_of_a_scrolled_window_when_resized", () => {
        const buffer = new LineBuffer(3);
        ["a", "b", "c", "d", "e"].forEach((l) => buffer.addLine(l));
        buffer.oneUp();
        buffer.resize(2);
        expect(buffer.visible()).toEqual(["c", "d"]);
    });

    it("stops_scrolling_when_a_larger_window_reaches_the_tail", () => {
        const buffer = new LineBuffer(2);
        ["a", "b", "c", "d"].forEach((l) => buffer.addLine(l));
        buffer.oneUp();
        buffer.resize(4);
        expect(buffer.visible()).toEqual(["a", "b", "c", "d"]);
        expect(buffer.isScrolling).toBe(false);
    });

    it("stays_on_the_oldest_line_when_a_full_backlog_drops_one", () => {
        const buffer = new LineBuffer(3);
        for (let i = 0; i < BUFFER_LIMIT; i++) {
            buffer.addLine(`l${i}`);
        }
        buffer.setLive("typing");
        while (buffer.oneUp());
        expect(buffer.visible()).toEqual(["l0", "l1", "l2"]);
        buffer.commitLive("typed");
        expect(buffer.visible()).toEqual(["l1", "l2", "l3"]);
    });
});

describe("Display", () => {
    let root;
    beforeEach(() => {
        vi.useFakeTimers();
        root = document.createElement("div");
        document.body.appendChild(root);
    });
    afterEach(() => {
        vi.useRealTimers();
        root.remove();
    });

    function make(opts = {}) {
        const display = new Display(root, { reducedMotion: true, ...opts });
        display["_root"] = root;
        return display;
    }

    it("creates_fallback_rows_when_unsized", () => {
        const display = make();
        expect(display.rowCount).toBe(8);
        expect(root.getAttribute("aria-live")).toBe("polite");
    });

    it("writes_lines_in_order_and_shifts_when_full", () => {
        const display = make();
        for (let i = 0; i < 10; i++) {
            display.writeLine(`line ${i}`);
        }
        expect(rows(display)[0]).toBe("line 2");
        expect(rows(display)[7]).toBe("line 9");
    });

    it("types_characters_over_time_when_motion_is_allowed", () => {
        const display = make({ reducedMotion: false });
        display.writeLine("abc");
        display.writeLine("def");
        vi.advanceTimersByTime(12 * 3 + 1);
        expect(rows(display)[0]).toBe("abc");
        expect(rows(display)[1]).toBe("");
        vi.advanceTimersByTime(12 * 3 + 1);
        expect(rows(display)[1]).toBe("def");
    });

    it("splits_long_lines", () => {
        const display = make();
        display.writeLine("x".repeat(90));
        expect(rows(display)[0]).toHaveLength(50);
        expect(rows(display)[1]).toHaveLength(40);
    });

    it("pending_choice_updates_in_place_until_final", () => {
        const display = make();
        display.writeLine("Hours:");
        display.pendingChoice("Hours: 1");
        display.pendingChoice("Hours: 2");
        expect(rows(display)[1]).toBe("Hours: 2");
        expect(display.isPending).toBe(true);
        display.writeLine("queued");
        expect(rows(display)[2]).toBe("");
        display.pendingChoice("Hours set: 2", true);
        expect(display.isPending).toBe(false);
        expect(rows(display)[1]).toBe("Hours set: 2");
        expect(rows(display)[2]).toBe("queued");
    });

    it("clear_resets_everything", () => {
        const display = make();
        display.writeLine("a");
        display.pendingChoice("b");
        display.clear();
        expect(rows(display).every((t) => t === "")).toBe(true);
        expect(display.isPending).toBe(false);
        display.writeLine("c");
        expect(rows(display)[0]).toBe("c");
    });

    it("clear_drops_the_line_being_typed_and_those_behind_it", () => {
        const display = make({ reducedMotion: false });
        display.writeLine("typing");
        display.writeLine("waiting");
        vi.advanceTimersByTime(12 * 2);
        display.clear();
        vi.advanceTimersByTime(12 * 100);
        expect(rows(display).join("")).toBe("");
        display.writeLine("new");
        vi.advanceTimersByTime(12 * 100);
        expect(rows(display).join("")).toBe("new");
    });

    describe("a choice edited while its prompt is still typed", () => {
        const PROMPT = "Hours?";
        const filled = (display) => rows(display).filter((text) => text !== "");
        const finishTyping = () => vi.advanceTimersByTime(12 * 100);

        function promptFor(choice) {
            const display = make({ reducedMotion: false });
            display.writeLine(PROMPT);
            display.pendingChoice(choice);
            vi.advanceTimersByTime(12);
            return display;
        }

        it("accepts_an_early_confirmation", () => {
            const display = promptFor("Hours: 1");
            display.pendingChoice("Hours set: 1", true);
            display.writeLine("Sent");
            finishTyping();
            expect(filled(display)).toEqual([PROMPT, "Hours set: 1", "Sent"]);
            expect(display.isPending).toBe(false);
        });

        it("accepts_an_early_change", () => {
            const display = promptFor("Hours: 1");
            display.pendingChoice("Hours: 2");
            finishTyping();
            expect(filled(display)).toEqual([PROMPT, "Hours: 2"]);
            display.pendingChoice("Hours set: 2", true);
            display.writeLine("Sent");
            finishTyping();
            expect(filled(display)).toEqual([PROMPT, "Hours set: 2", "Sent"]);
        });

        it("counts_as_pending_so_that_it_can_be_cancelled", () => {
            expect(promptFor("Hours: 1").isPending).toBe(true);
        });
    });

    it("keeps_the_fallback_rows_without_a_stylesheet", () => {
        const display = make();
        display.resize(1000);
        expect(display.rowCount).toBe(8);
    });

    describe("row count", () => {
        const ROW_PX = 16.2;
        const SLACK_PX = 1;
        const heightOf = (count) => count * ROW_PX + SLACK_PX;
        const filled = (display) => rows(display).filter((t) => t !== "");
        const styles = document.createElement("style");
        const setRowHeight = (px) => {
            styles.textContent = `.display2Rows { line-height: ${px}px; }`;
        };

        beforeEach(() => {
            setRowHeight(ROW_PX);
            document.head.append(styles);
        });
        afterEach(() => styles.remove());

        function makeWithRows(count, opts) {
            const display = make(opts);
            display.resize(heightOf(count));
            return display;
        }

        function write(display, count) {
            for (let i = 0; i < count; i++) {
                display.writeLine(`line ${i}`);
            }
        }

        it("leaves_out_the_padding_when_counting_rows", () => {
            root.style.padding = `${ROW_PX}px 0`;
            Object.defineProperty(root, "clientHeight", { value: heightOf(6) });
            expect(make().rowCount).toBe(4);
        });

        it("leaves_out_the_gap_above_the_first_row", () => {
            styles.textContent += `.display2Rows { margin-top: ${ROW_PX}px; }`;
            Object.defineProperty(root, "clientHeight", { value: heightOf(6) });
            expect(make().rowCount).toBe(5);
        });

        it("counts_with_the_row_height_of_the_stylesheet", () => {
            const display = makeWithRows(6);
            setRowHeight(ROW_PX * 2);
            display.resize(heightOf(6));
            expect(display.rowCount).toBe(3);
        });

        it("tells_the_stylesheet_how_many_rows_there_are", () => {
            makeWithRows(5);
            const { style } = root.querySelector(".display2Rows");
            expect(style.getPropertyValue("--rows")).toBe("5");
        });

        it("counts_again_when_the_stylesheet_arrives_late", () => {
            styles.remove();
            const observed = [];
            let notify;
            vi.stubGlobal(
                "ResizeObserver",
                class {
                    constructor(callback) {
                        notify = callback;
                    }
                    observe(element) {
                        observed.push(element);
                    }
                    disconnect() {}
                }
            );
            Object.defineProperty(root, "clientHeight", { value: heightOf(5) });
            const display = make();
            expect(display.rowCount).toBe(8);
            document.head.append(styles);
            notify();
            expect(observed).toContain(root.querySelector(".display2Rows"));
            expect(display.rowCount).toBe(5);
            vi.unstubAllGlobals();
        });

        it("follows_the_observed_height", () => {
            let notify;
            const disconnect = vi.fn();
            vi.stubGlobal(
                "ResizeObserver",
                class {
                    constructor(callback) {
                        notify = callback;
                    }
                    observe() {}
                    disconnect = disconnect;
                }
            );
            const display = make();
            root.style.paddingTop = `${ROW_PX}px`;
            Object.defineProperty(root, "clientHeight", { value: heightOf(6) });
            notify();
            expect(display.rowCount).toBe(5);
            display.destroy();
            expect(disconnect).toHaveBeenCalled();
            vi.unstubAllGlobals();
        });

        it("ignores_a_display_that_is_not_laid_out", () => {
            const display = makeWithRows(5);
            display.resize(0);
            expect(display.rowCount).toBe(5);
        });

        it("keeps_the_row_elements_when_the_count_is_unchanged", () => {
            const display = makeWithRows(5);
            const before = [...root.querySelectorAll("p")];
            display.resize(heightOf(5) + ROW_PX / 2);
            expect([...root.querySelectorAll("p")]).toEqual(before);
        });

        it("drops_lines_from_the_top_when_it_shrinks", () => {
            const display = makeWithRows(5);
            write(display, 5);
            display.resize(heightOf(3));
            expect(rows(display)).toEqual(["line 2", "line 3", "line 4"]);
        });

        it("shows_older_lines_again_when_it_grows", () => {
            const display = makeWithRows(3);
            write(display, 6);
            display.resize(heightOf(5));
            expect(rows(display)).toEqual(["line 1", "line 2", "line 3", "line 4", "line 5"]);
        });

        it("fills_every_row_again_after_shrinking_and_growing_back", () => {
            const display = makeWithRows(5);
            write(display, 5);
            display.resize(heightOf(3));
            display.resize(heightOf(5));
            expect(rows(display)).toEqual(["line 0", "line 1", "line 2", "line 3", "line 4"]);
        });

        it("writes_below_the_last_line_after_growing_past_the_backlog", () => {
            const display = makeWithRows(2);
            write(display, 3);
            display.resize(heightOf(5));
            display.writeLine("next");
            expect(rows(display)).toEqual(["line 0", "line 1", "line 2", "next", ""]);
        });

        it("keeps_a_pending_choice_editable_across_a_resize", () => {
            const display = makeWithRows(4);
            write(display, 6);
            display.pendingChoice("Container: 1");
            display.writeLine("queued");
            display.resize(heightOf(2));
            display.pendingChoice("Container: 2");
            expect(rows(display)).toEqual(["line 5", "Container: 2"]);
            display.pendingChoice("Container 2 selected", true);
            expect(rows(display)).toEqual(["Container 2 selected", "queued"]);
        });

        it("keeps_typing_the_same_line_across_a_resize", () => {
            const display = makeWithRows(3, { reducedMotion: false });
            display.writeLine("abcdef");
            vi.advanceTimersByTime(12 * 3);
            display.resize(heightOf(1));
            expect(rows(display)).toEqual(["abc"]);
            display.resize(heightOf(4));
            vi.advanceTimersByTime(12 * 3);
            expect(filled(display)).toEqual(["abcdef"]);
        });

        it("returns_to_a_pending_choice_edited_while_scrolled", () => {
            const display = makeWithRows(3);
            write(display, 6);
            display.pendingChoice("Container: 1");
            display.scrollUp();
            display.scrollUp();
            expect(rows(display)).toEqual(["line 2", "line 3", "line 4"]);
            display.pendingChoice("Container: 2");
            expect(rows(display)).toEqual(["line 4", "line 5", "Container: 2"]);
        });

        it("keeps_a_pending_choice_below_a_scrolled_and_resized_view", () => {
            const display = makeWithRows(3);
            write(display, 6);
            display.pendingChoice("Container: 1");
            display.scrollUp();
            display.resize(heightOf(2));
            expect(rows(display)).toEqual(["line 4", "line 5"]);
            display.scrollDown();
            expect(rows(display)).toEqual(["line 5", "Container: 1"]);
        });

        it("types_out_of_sight_while_scrolled_up_and_resized", () => {
            const display = makeWithRows(2, { reducedMotion: false });
            ["a", "b", "c"].forEach((text) => display.writeLine(text));
            vi.advanceTimersByTime(12 * 3);
            display.writeLine("long");
            vi.advanceTimersByTime(12 * 2);
            display.scrollUp();
            display.scrollUp();
            vi.advanceTimersByTime(12);
            expect(rows(display)).toEqual(["a", "b"]);
            display.resize(heightOf(1));
            vi.advanceTimersByTime(12 * 5);
            expect(rows(display)).toEqual(["b"]);
            display.scrollDown();
            display.scrollDown();
            expect(rows(display)).toEqual(["long"]);
        });

        it("keeps_a_confirmed_choice_in_the_backlog", () => {
            const display = makeWithRows(2);
            display.pendingChoice("Hours: 1");
            display.pendingChoice("Hours set: 1", true);
            write(display, 3);
            display.scrollUp();
            display.scrollUp();
            expect(rows(display)).toEqual(["Hours set: 1", "line 0"]);
        });

        it("returns_to_the_tail_when_a_new_line_is_written", () => {
            const display = makeWithRows(2);
            write(display, 5);
            display.scrollUp();
            display.scrollUp();
            display.writeLine("next");
            expect(rows(display)).toEqual(["line 4", "next"]);
        });

        describe("with wrapped lines", () => {
            const WRAPPED_ROWS = 3;
            const LIST_TOP_PX = 60;

            /**
             * Lays the lines out like the stylesheet: each takes `WRAPPED_ROWS`
             * rows, and the last one ends at the bottom once the space is used up.
             */
            function wrapEveryLine(rowCount) {
                const list = root.querySelector(".display2Rows");
                vi.spyOn(list, "getBoundingClientRect").mockReturnValue({ top: LIST_TOP_PX });
                const first = root.querySelector("p");
                vi.spyOn(first, "getBoundingClientRect").mockImplementation(() => {
                    const lines = [...root.querySelectorAll("p")].filter((p) => p.textContent);
                    const overflow = Math.max(0, lines.length * WRAPPED_ROWS - rowCount);
                    return { top: LIST_TOP_PX - overflow * ROW_PX };
                });
            }

            /** The lines that fit from the bottom up. */
            const readable = (display, rowCount) =>
                filled(display).slice(-Math.floor(rowCount / WRAPPED_ROWS));

            it.each([4, 12])("makes_each_of_%s_lines_readable_in_both_directions", (count) => {
                const display = makeWithRows(6);
                write(display, count);
                wrapEveryLine(6);
                const all = Array.from({ length: count }, (_, i) => `line ${i}`);
                for (const scroll of ["scrollUp", "scrollDown"]) {
                    const seen = new Set(readable(display, 6));
                    for (let i = 0; i < count; i++) {
                        display[scroll]();
                        readable(display, 6).forEach((line) => seen.add(line));
                    }
                    expect([...seen].sort()).toEqual([...all].sort());
                }
                expect(filled(display).at(-1)).toBe(`line ${count - 1}`);
            });
        });
    });
});
