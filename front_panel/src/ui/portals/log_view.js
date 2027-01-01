import { isMainButtonDown } from "../../util/device.js";

/** Lines kept per log; older ones are dropped from the DOM. */
export const MAX_LOG_LINES = 500;

/** Shortest time between two writes: every write makes the browser lay out the log. */
const WRITE_INTERVAL_MS = 100;
/** Writing waits this long after the reader's last scroll step, or it would stop a smooth scroll. */
const SCROLL_REST_MS = 150;
/** How far from the end still counts as being there. */
const END_TOLERANCE_PX = 8;

/**
 * Where a reader is: following the newest line, or at a share of the height of
 * the line that is the first in view.
 * @typedef {{ line: Element, share: number } | null} ReadingPlace  null while following
 */

/**
 * The scrolling list of lines in a container window. It follows the newest line
 * only while the reader is at the end, and otherwise keeps what they read in
 * place while lines arrive, old lines go and the window changes its size.
 */
export class LogView {
    #abort = new AbortController();
    #waiting = [];
    #timer = null;
    #lastWriteAt = -Infinity;
    #isFollowing = true;
    /** Scroll position after the last own change; a different one is the reader's doing. */
    #knownTop = 0;
    #isHeld = false;
    #scrolledAt = -Infinity;
    /** Reading place noted by `conceal`; undefined while the log is on screen. */
    #concealedPlace = undefined;

    /** @param {string} label  Accessible name of the log. */
    constructor(label) {
        this.element = document.createElement("div");
        this.element.className = "log-container";
        this.element.tabIndex = 0;
        this.element.setAttribute("role", "log");
        this.element.setAttribute("aria-label", label);

        const { signal } = this.#abort;
        this.element.addEventListener("pointerdown", (e) => this.#hold(e), { signal });
        this.element.addEventListener("wheel", () => this.#holdForScroll(), {
            signal,
            passive: true,
        });
        this.element.addEventListener("keydown", (e) => this.#onKey(e), { signal });
        this.element.addEventListener("scroll", () => this.#onScroll(), { signal });
        document.addEventListener("pointermove", (e) => isMainButtonDown(e) || this.#release(), {
            signal,
        });
        document.addEventListener("pointerup", () => this.#release(), { signal });
        document.addEventListener("pointercancel", () => this.#release(), { signal });
    }

    get lineCount() {
        return this.element.childElementCount;
    }

    /** Adds a line at the end, at once or together with the next ones. */
    add(text) {
        this.#waiting.push(text);
        if (this.#waiting.length > MAX_LOG_LINES) {
            this.#waiting.shift();
        }
        this.#scheduleWrite();
    }

    clear() {
        this.#waiting = [];
        this.element.replaceChildren();
        if (this.#isConcealed) {
            this.#concealedPlace = null;
        }
    }

    /**
     * Notes where the reader is, before a change that lays the lines out anew.
     * @returns {ReadingPlace}
     */
    notePlace() {
        if (this.#isConcealed) {
            return this.#concealedPlace;
        }
        const { scrollTop } = this.element;
        if (scrollTop !== this.#knownTop) {
            this.#isFollowing = this.#isAtEnd();
            this.#knownTop = scrollTop;
        }
        if (this.#isFollowing && !this.#hasSelection()) {
            return null;
        }
        const line = this.#lineAt(scrollTop);
        return line && { line, share: (scrollTop - line.offsetTop) / (line.offsetHeight || 1) };
    }

    /**
     * Goes back to a noted place. If its line has been dropped meanwhile, the
     * oldest line left takes its place. A log that has grown until its end is in
     * view follows from then on.
     * @param {ReadingPlace} place
     */
    showPlace(place) {
        if (this.#isConcealed) {
            return;
        }
        const top = place === null ? this.element.scrollHeight : this.#topOf(place);
        if (Math.abs(top - this.element.scrollTop) >= 1) {
            this.element.scrollTop = top;
        }
        this.#knownTop = this.element.scrollTop;
        this.#isFollowing = this.#isAtEnd() || (this.#isFollowing && this.#hasSelection());
    }

    /** Call before the log is hidden: a hidden element has no scroll position to read. */
    conceal() {
        this.#concealedPlace = this.notePlace();
    }

    /** Call once the log is on screen again. */
    reveal() {
        const place = this.#concealedPlace;
        this.#concealedPlace = undefined;
        this.showPlace(place);
    }

    destroy() {
        this.#abort.abort();
        clearTimeout(this.#timer);
        this.#waiting = [];
    }

    get #isConcealed() {
        return this.#concealedPlace !== undefined;
    }

    #isAtEnd() {
        const { scrollTop, scrollHeight, clientHeight } = this.element;
        return scrollHeight - scrollTop - clientHeight <= END_TOLERANCE_PX;
    }

    #scheduleWrite() {
        if (this.#timer !== null || this.#isHeld || this.#waiting.length === 0) {
            return;
        }
        const dueAt = Math.max(
            this.#lastWriteAt + WRITE_INTERVAL_MS,
            this.#scrolledAt + SCROLL_REST_MS
        );
        const wait = dueAt - performance.now();
        if (wait <= 0) {
            this.#write();
            return;
        }
        this.#timer = setTimeout(() => {
            this.#timer = null;
            this.#scheduleWrite();
        }, wait);
    }

    #write() {
        const place = this.notePlace();
        const fragment = document.createDocumentFragment();
        for (const text of this.#waiting) {
            const line = document.createElement("div");
            line.textContent = text;
            fragment.appendChild(line);
        }
        this.#waiting = [];
        this.element.appendChild(fragment);
        while (this.lineCount > MAX_LOG_LINES) {
            this.element.firstElementChild.remove();
        }
        this.showPlace(place);
        this.#lastWriteAt = performance.now();
    }

    /**
     * Stops writing while the main button is down in the text, so that the lines do
     * not move under a selection being made. The scrollbar is left out, because
     * browsers do not report every release on it.
     */
    #hold(event) {
        const isOnScrollbar =
            event.target === this.element && event.offsetX >= this.element.clientWidth;
        this.#isHeld = event.button === 0 && !isOnScrollbar;
    }

    #holdForScroll() {
        this.#scrolledAt = performance.now();
    }

    /**
     * Goes to the end at once for the End key. The browser's own smooth scroll
     * can begin after the next lines are written, and would then stop short.
     */
    #onKey(event) {
        this.#holdForScroll();
        if (event.key === "End" && !event.shiftKey) {
            event.preventDefault();
            this.showPlace(null);
        }
    }

    #onScroll() {
        if (this.element.scrollTop !== this.#knownTop) {
            this.#holdForScroll();
        }
    }

    #release() {
        if (this.#isHeld) {
            this.#isHeld = false;
            this.#scheduleWrite();
        }
    }

    #hasSelection() {
        const selection = document.getSelection();
        return (
            selection !== null &&
            !selection.isCollapsed &&
            this.element.contains(selection.anchorNode)
        );
    }

    /** The line that covers a scroll position. */
    #lineAt(top) {
        const lines = this.element.children;
        let low = 0;
        let high = lines.length - 1;
        while (low < high) {
            const middle = (low + high) >> 1;
            if (lines[middle].offsetTop + lines[middle].offsetHeight > top) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        return lines[low] ?? null;
    }

    #topOf({ line, share }) {
        return line.isConnected ? line.offsetTop + share * line.offsetHeight : 0;
    }
}
