// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";

import { attachScrollHint } from "./scroll_hint.js";

/** A column with `content` px in a window of 500 px. */
function createColumn(content) {
    const column = document.createElement("aside");
    column.append(document.createElement("div"));
    Object.defineProperties(column, {
        clientHeight: { value: 500 },
        scrollHeight: { get: () => content.px },
    });
    attachScrollHint(column);
    return column;
}

const isMarked = (column) => column.querySelector(".more-below--visible") !== null;

describe("attachScrollHint", () => {
    afterEach(() => vi.unstubAllGlobals());

    it("marks_a_column_only_while_there_is_more_below", () => {
        const column = createColumn({ px: 600 });
        const marked = [isMarked(column)];
        for (const scrollTop of [60, 99.4, 20]) {
            column.scrollTop = scrollTop;
            column.dispatchEvent(new Event("scroll"));
            marked.push(isMarked(column));
        }
        expect(marked).toEqual([true, true, false, true]);
    });

    it("leaves_a_column_that_fits_unmarked", () => {
        expect(isMarked(createColumn({ px: 500 }))).toBe(false);
    });

    it("follows_sections_that_open_and_close", () => {
        const reportsOf = new Map();
        vi.stubGlobal(
            "ResizeObserver",
            class {
                constructor(callback) {
                    this.callback = callback;
                }
                observe(element) {
                    reportsOf.set(element, this.callback);
                }
            }
        );
        const content = { px: 500 };
        const column = createColumn(content);
        const marked = [column, column.firstElementChild].map((resized) => {
            content.px = 500;
            column.dispatchEvent(new Event("scroll"));
            content.px = 900;
            reportsOf.get(resized)();
            return isMarked(column);
        });
        expect(marked).toEqual([true, true]);
    });

    it("is_hidden_from_screen_readers", () => {
        const hint = createColumn({ px: 600 }).querySelector(".more-below");
        expect(hint.getAttribute("aria-hidden")).toBe("true");
    });
});
