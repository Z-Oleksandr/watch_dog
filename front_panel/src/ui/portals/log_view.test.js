// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeScrollLayout } from "../../../test/fake_scroll_layout.js";
import { LogView, MAX_LOG_LINES } from "./log_view.js";

const LINE_PX = 20;
const WRITE_MS = 100;

describe("LogView", () => {
    let log;
    let layout;

    beforeEach(() => {
        vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
        log = new LogView("Log lines of web");
        document.body.appendChild(log.element);
        layout = { height: 100, heightOf: () => LINE_PX };
        fakeScrollLayout(log.element, layout);
    });

    afterEach(() => {
        document.getSelection().removeAllRanges();
        log.destroy();
        log.element.remove();
        vi.useRealTimers();
    });

    const element = () => log.element;
    const end = () => element().scrollHeight - element().clientHeight;
    const settle = () => vi.advanceTimersByTime(WRITE_MS);

    function add(count, name = "line") {
        for (let i = 0; i < count; i++) {
            log.add(`${name} ${i}`);
        }
        settle();
    }

    /** The first line in view and how far it is scrolled past. */
    function firstInView() {
        const { scrollTop, children } = element();
        const line = [...children].find((l) => l.offsetTop + l.offsetHeight > scrollTop);
        return [line.textContent, scrollTop - line.offsetTop];
    }

    function press(type, target, init) {
        target.dispatchEvent(new MouseEvent(type, { bubbles: true, buttons: 1, ...init }));
    }

    function selectLine(index) {
        document.getSelection().selectAllChildren(element().children[index]);
    }

    it("follows_new_lines_at_the_end", () => {
        add(20);
        add(5, "new");
        expect(element().scrollTop).toBe(end());
    });

    it("leaves_a_reader_who_scrolled_up_where_they_are", () => {
        add(20);
        element().scrollTop = 130;
        add(5, "new");
        expect(firstInView()).toEqual(["line 6", 10]);
    });

    it("follows_again_once_the_reader_is_back_at_the_end", () => {
        add(20);
        element().scrollTop = 130;
        add(1, "new");
        element().scrollTop = end();
        add(5, "newer");
        expect(element().scrollTop).toBe(end());
    });

    it("keeps_the_text_in_place_when_old_lines_are_dropped", () => {
        add(MAX_LOG_LINES);
        element().scrollTop = 130;
        add(4, "new");
        expect(firstInView()).toEqual(["line 6", 10]);
    });

    it("shows_the_oldest_line_left_when_the_one_being_read_is_dropped", () => {
        add(MAX_LOG_LINES);
        element().scrollTop = 130;
        add(50, "new");
        expect(firstInView()).toEqual(["line 50", 0]);
    });

    it("keeps_the_share_of_a_long_line_when_the_lines_wrap_anew", () => {
        const isLong = (line) => line.textContent === "line 3";
        layout.heightOf = (line) => (isLong(line) ? 800 : LINE_PX);
        add(20);
        element().scrollTop = 3 * LINE_PX + 600;
        const place = log.notePlace();
        layout.heightOf = (line) => (isLong(line) ? 400 : LINE_PX);
        log.showPlace(place);
        expect(firstInView()).toEqual(["line 3", 300]);
    });

    it("stays_at_the_end_when_the_window_changes_its_size", () => {
        add(20);
        const place = log.notePlace();
        layout.height = 60;
        log.showPlace(place);
        expect(element().scrollTop).toBe(end());
    });

    it("follows_once_the_window_has_grown_until_the_end_is_in_view", () => {
        add(20);
        element().scrollTop = end() - 60;
        const place = log.notePlace();
        layout.height = 300;
        log.showPlace(place);
        add(5, "new");
        expect(element().scrollTop).toBe(end());
    });

    it("leaves_the_reader_in_place_when_the_window_grows_and_shrinks_again", () => {
        add(20);
        element().scrollTop = end() - 60;
        const place = log.notePlace();
        for (const height of [300, 100]) {
            layout.height = height;
            log.showPlace(place);
        }
        add(5, "new");
        expect(firstInView()).toEqual(["line 12", 0]);
    });

    it("counts_a_reader_a_few_pixels_above_the_end_as_being_there", () => {
        add(20);
        element().scrollTop = end() - 8;
        add(5, "new");
        expect(element().scrollTop).toBe(end());
    });

    it("follows_from_the_start_after_it_was_cleared", () => {
        add(20);
        element().scrollTop = 130;
        log.notePlace();
        log.clear();
        add(20, "new");
        expect([log.lineCount, element().scrollTop]).toEqual([20, end()]);
    });

    describe("while hidden", () => {
        beforeEach(() => {
            let isHidden = false;
            layout.isHidden = () => isHidden;
            layout.hide = () => {
                log.conceal();
                isHidden = true;
            };
            layout.show = () => {
                isHidden = false;
                element().scrollTop = 0;
                log.reveal();
            };
        });

        it("remembers_the_reading_place_while_lines_arrive", () => {
            add(MAX_LOG_LINES);
            element().scrollTop = 130;
            layout.hide();
            add(4, "new");
            layout.show();
            expect(firstInView()).toEqual(["line 6", 10]);
        });

        it("moves_on_to_the_oldest_line_when_the_noted_one_is_dropped", () => {
            add(MAX_LOG_LINES);
            element().scrollTop = 130;
            layout.hide();
            add(50, "new");
            layout.show();
            expect(firstInView()).toEqual(["line 50", 0]);
        });

        it("returns_to_the_end_when_it_was_cleared_meanwhile", () => {
            add(20);
            element().scrollTop = 130;
            layout.hide();
            log.clear();
            add(20, "new");
            layout.show();
            expect(element().scrollTop).toBe(end());
        });

        it("returns_to_the_end_for_a_reader_who_was_there", () => {
            add(20);
            layout.hide();
            add(5, "new");
            layout.show();
            expect(element().scrollTop).toBe(end());
        });
    });

    describe("selecting text", () => {
        it.each(["pointerup", "pointercancel"])("writes_nothing_until_%s", (release) => {
            add(20);
            press("pointerdown", element().children[3]);
            add(5, "new");
            const held = log.lineCount;
            press(release, document);
            settle();
            expect([held, log.lineCount]).toEqual([20, 25]);
        });

        it.each([
            ["goes_on", 1, 20],
            ["ends_once_only_another_button_is_down", 2, 25],
        ])("holding_%s_while_the_pointer_moves", (_name, buttons, count) => {
            add(20);
            press("pointerdown", element().children[3]);
            press("pointermove", document, { buttons });
            add(5, "new");
            expect(log.lineCount).toBe(count);
        });

        it("writes_nothing_on_a_release_after_it_was_destroyed", () => {
            add(20);
            press("pointerdown", element().children[3]);
            add(5, "new");
            log.destroy();
            press("pointerup", document);
            settle();
            expect(log.lineCount).toBe(20);
        });

        it("follows_while_text_elsewhere_on_the_page_is_selected", () => {
            const other = document.body.appendChild(document.createElement("p"));
            other.textContent = "elsewhere";
            add(20);
            document.getSelection().selectAllChildren(other);
            add(5, "new");
            other.remove();
            expect(element().scrollTop).toBe(end());
        });

        it("holds_back_the_first_line_after_a_quiet_time", () => {
            add(20);
            vi.advanceTimersByTime(1000);
            press("pointerdown", element().children[3]);
            log.add("new");
            expect(log.lineCount).toBe(20);
        });

        it("holds_back_lines_that_were_already_waiting", () => {
            add(20);
            log.add("waiting");
            press("pointerdown", element().children[3]);
            settle();
            expect(log.lineCount).toBe(20);
        });

        it("goes_on_writing_after_a_press_of_another_button", () => {
            add(20);
            press("pointerdown", element().children[3], { button: 2, buttons: 2 });
            add(5, "new");
            expect(log.lineCount).toBe(25);
        });

        it("goes_on_writing_while_the_scrollbar_is_held", () => {
            add(20);
            const event = new MouseEvent("pointerdown", { bubbles: true, buttons: 1 });
            Object.defineProperty(event, "offsetX", { value: element().clientWidth + 2 });
            element().dispatchEvent(event);
            add(5, "new");
            expect(log.lineCount).toBe(25);
        });

        it("notices_a_release_it_was_not_told_about", () => {
            add(20);
            press("pointerdown", element().children[3]);
            add(5, "new");
            press("pointermove", document, { buttons: 0 });
            settle();
            expect(log.lineCount).toBe(25);
        });

        it("does_not_follow_while_text_is_selected_and_resumes_afterwards", () => {
            add(20);
            const before = element().scrollTop;
            selectLine(17);
            add(5, "new");
            const during = element().scrollTop;
            document.getSelection().removeAllRanges();
            add(1, "newer");
            expect([during, element().scrollTop]).toEqual([before, end()]);
        });
    });

    describe("while the reader scrolls", () => {
        const SCROLL_REST_MS = 150;

        function scrollTo(top) {
            element().scrollTop = top;
            element().dispatchEvent(new Event("scroll"));
        }

        beforeEach(() => {
            add(20);
            vi.advanceTimersByTime(1000);
        });

        it("writes_nothing_until_the_scrolling_has_rested", () => {
            scrollTo(130);
            log.add("new");
            vi.advanceTimersByTime(SCROLL_REST_MS - 1);
            scrollTo(100);
            vi.advanceTimersByTime(SCROLL_REST_MS - 1);
            const during = log.lineCount;
            vi.advanceTimersByTime(1);
            expect([during, log.lineCount]).toEqual([20, 21]);
        });

        it.each([
            ["wheel", new Event("wheel")],
            ["key", new KeyboardEvent("keydown", { key: "PageUp" })],
        ])("waits_from_the_%s_on_before_anything_has_moved", (_name, event) => {
            element().dispatchEvent(event);
            log.add("new");
            expect(log.lineCount).toBe(20);
        });

        it("does_not_wait_for_its_own_scrolling", () => {
            element().dispatchEvent(new Event("scroll"));
            log.add("new");
            expect(log.lineCount).toBe(21);
        });

        it("goes_to_the_end_at_once_with_the_end_key_and_follows", () => {
            scrollTo(130);
            const event = new KeyboardEvent("keydown", { key: "End", cancelable: true });
            element().dispatchEvent(event);
            expect([event.defaultPrevented, element().scrollTop]).toEqual([true, end()]);
            vi.advanceTimersByTime(SCROLL_REST_MS);
            add(5, "new");
            expect(element().scrollTop).toBe(end());
        });

        it("leaves_selecting_with_shift_and_end_to_the_browser", () => {
            const init = { key: "End", shiftKey: true, cancelable: true };
            const event = new KeyboardEvent("keydown", init);
            element().dispatchEvent(event);
            expect(event.defaultPrevented).toBe(false);
        });
    });

    describe("writing", () => {
        it("shows_the_first_line_at_once", () => {
            log.add("first");
            expect(element().textContent).toBe("first");
        });

        it("writes_at_most_ten_times_a_second", () => {
            const append = vi.spyOn(element(), "appendChild");
            for (let i = 0; i < 200; i++) {
                log.add(`line ${i}`);
                vi.advanceTimersByTime(5);
            }
            settle();
            expect(append.mock.calls.length).toBeLessThanOrEqual(11);
            expect(log.lineCount).toBe(200);
        });

        it("keeps_at_most_the_newest_lines_while_they_wait_and_on_screen", () => {
            add(MAX_LOG_LINES * 2);
            expect(log.lineCount).toBe(MAX_LOG_LINES);
            expect(element().lastChild.textContent).toBe(`line ${MAX_LOG_LINES * 2 - 1}`);
        });

        it("lets_only_the_newest_lines_wait", () => {
            add(1);
            press("pointerdown", element().firstChild);
            add(MAX_LOG_LINES * 2);
            const create = vi.spyOn(document, "createElement");
            press("pointerup", document);
            settle();
            expect(create).toHaveBeenCalledTimes(MAX_LOG_LINES);
        });

        it("shows_markup_as_text", () => {
            log.add("<b>bold</b>");
            expect(element().querySelector("b")).toBeNull();
            expect(element().textContent).toBe("<b>bold</b>");
        });

        it("writes_nothing_after_it_is_destroyed", () => {
            add(1);
            log.add("late");
            log.add("later");
            log.destroy();
            const before = log.lineCount;
            settle();
            expect(log.lineCount).toBe(before);
        });
    });
});
