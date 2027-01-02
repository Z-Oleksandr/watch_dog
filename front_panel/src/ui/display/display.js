import { log } from "../../util/logger.js";
import { LineBuffer } from "./buffer.js";

const MAX_LINE_CHARS = 80;
const SPLIT_AT = 50;
const CHAR_INTERVAL_MS = 12;
const FALLBACK_ROWS = 8;
const MAX_QUEUE = 100;

/** How a queued line is written. */
const WRITE = Object.freeze({ TYPED: "typed", AT_ONCE: "at once", CHOICE: "choice" });

/** Height inside the padding, which is what the rows have to fit into. */
function contentHeight(element) {
    const { paddingTop, paddingBottom } = getComputedStyle(element);
    return element.clientHeight - (parseFloat(paddingTop) || 0) - (parseFloat(paddingBottom) || 0);
}

/**
 * The teleprinter: as many rows as fit its height, typing lines out one
 * character at a time, with a scrollable backlog and a "pending choice" row
 * that an operator edits with the +/- buttons before confirming.
 *
 * The line buffer is the single source of what is on screen: every event
 * changes it and then renders, so scrolling, typing, a pending choice and a
 * change of height combine freely. Writes are serialized through one queue,
 * which waits while a line is typed or a choice is pending. Reduced-motion
 * users get lines set at once.
 *
 * The stylesheet decides how high a row is. Safari may run this before the
 * stylesheet is there, so the rows are also counted again when their list
 * changes its height.
 */
export class Display {
    #list;
    #rows = [];
    #shown = [];
    #buffer;
    #queue = [];
    #isPending = false;
    #typingTimer = null;
    #reducedMotion;
    #resizeObserver = null;

    /**
     * @param {HTMLElement} root
     * @param {{ reducedMotion?: boolean }} [options]
     */
    constructor(root, { reducedMotion = false } = {}) {
        this.#reducedMotion = reducedMotion;
        this.#list = document.createElement("div");
        this.#list.className = "display2Rows";
        root.appendChild(this.#list);
        const rowCount = this.#rowsIn(this.#heightForRows(root)) ?? FALLBACK_ROWS;
        this.#buffer = new LineBuffer(rowCount);

        root.setAttribute("role", "log");
        root.setAttribute("aria-live", "polite");
        this.#setRowCount(rowCount);

        if (globalThis.ResizeObserver) {
            this.#resizeObserver = new ResizeObserver(() => this.resize(this.#heightForRows(root)));
            this.#resizeObserver.observe(root);
            this.#resizeObserver.observe(this.#list);
        }
    }

    get rowCount() {
        return this.#rows.length;
    }

    /** In pixels, NaN without a stylesheet. */
    get rowHeight() {
        return parseFloat(getComputedStyle(this.#list).lineHeight);
    }

    /** Whether a choice is being edited, or waits for the lines before it to be typed. */
    get isPending() {
        return this.#isPending || this.#queuedChoice() !== undefined;
    }

    get queueLength() {
        return this.#queue.length;
    }

    /** Types a line at the bottom of the display, queued behind earlier writes. */
    writeLine(text) {
        const line = String(text);
        if (line.length > MAX_LINE_CHARS) {
            this.writeLine(line.slice(0, SPLIT_AT));
            this.writeLine(line.slice(SPLIT_AT));
            return;
        }
        this.#enqueue({ text: line, write: WRITE.TYPED });
    }

    /**
     * Shows or updates an editable row, returning to the newest lines if the
     * operator had scrolled up. `final` commits the row to the backlog so the
     * next write lands below it. A choice that still waits behind other lines
     * is updated where it waits.
     */
    pendingChoice(text, final = false) {
        const line = String(text);
        if (line.length > MAX_LINE_CHARS) {
            log.warn("display", "pending choice text too long, ignored", { length: line.length });
            return;
        }
        if (!this.#isPending) {
            const op = { text: line, write: final ? WRITE.AT_ONCE : WRITE.CHOICE };
            const queued = this.#queuedChoice();
            if (queued) {
                Object.assign(queued, op);
            } else {
                this.#enqueue(op);
            }
            return;
        }
        this.#buffer.backToTail();
        if (final) {
            this.#isPending = false;
            this.#buffer.commitLive(line);
            this.#drain();
        } else {
            this.#buffer.setLive(line);
        }
        this.#render();
    }

    scrollUp() {
        if (this.#buffer.oneUp(this.#isTopHidden())) {
            this.#render();
        }
    }

    scrollDown() {
        if (this.#buffer.oneDown()) {
            this.#render();
        }
    }

    /**
     * Fits the rows to a new height. Lines, a pending choice, typing
     * and the scroll position carry over.
     * @param {number} height  Height for the rows, in pixels.
     */
    resize(height) {
        const rowCount = this.#rowsIn(height);
        if (rowCount === null || rowCount === this.rowCount) {
            return;
        }
        this.#setRowCount(rowCount);
        this.#buffer.resize(rowCount);
        this.#render();
    }

    clear() {
        this.#stopTyping();
        this.#isPending = false;
        this.#queue = [];
        this.#buffer.empty();
        this.#render();
    }

    destroy() {
        if (this.#resizeObserver) {
            this.#resizeObserver.disconnect();
        }
        this.clear();
        this.#setRowCount(0);
        this.#list.remove();
    }

    /** Whether wrapped lines push the first row out of the display. */
    #isTopHidden() {
        const top = this.#rows[0]?.getBoundingClientRect().top;
        return top < this.#list.getBoundingClientRect().top;
    }

    /** Height of the content without the gap above the first row. */
    #heightForRows(root) {
        const { marginTop } = getComputedStyle(this.#list);
        return contentHeight(root) - (parseFloat(marginTop) || 0);
    }

    /** @returns {number | null} null for an element that is not laid out or has no stylesheet */
    #rowsIn(height) {
        const { rowHeight } = this;
        if (!(height > 0 && rowHeight > 0)) {
            return null;
        }
        return Math.max(1, Math.floor(height / rowHeight));
    }

    #setRowCount(count) {
        for (const row of this.#rows.splice(count)) {
            row.remove();
        }
        this.#shown.length = Math.min(this.#shown.length, count);
        const fragment = document.createDocumentFragment();
        while (this.#rows.length < count) {
            const row = document.createElement("p");
            row.className = "display2Row";
            fragment.appendChild(row);
            this.#rows.push(row);
            this.#shown.push("");
        }
        this.#list.appendChild(fragment);
        this.#list.style.setProperty("--rows", count);
    }

    #queuedChoice() {
        return this.#queue.find(({ write }) => write === WRITE.CHOICE);
    }

    #enqueue(op) {
        if (this.#queue.length >= MAX_QUEUE) {
            this.#queue.shift();
            log.warn("display", "write queue full, dropped oldest line");
        }
        this.#queue.push(op);
        this.#drain();
        this.#render();
    }

    /** Writes queued lines until one has to be typed out or waits for a choice. */
    #drain() {
        while (this.#queue.length > 0 && !this.#isPending && this.#typingTimer === null) {
            const { text, write } = this.#queue.shift();
            this.#buffer.backToTail();
            if (write === WRITE.CHOICE) {
                this.#isPending = true;
                this.#buffer.setLive(text);
            } else if (write === WRITE.AT_ONCE || this.#reducedMotion || text.length === 0) {
                this.#buffer.addLine(text);
            } else {
                this.#type(text);
            }
        }
    }

    #type(text) {
        let typed = 0;
        this.#buffer.setLive("");
        this.#typingTimer = setInterval(() => {
            typed += 1;
            if (typed < text.length) {
                this.#buffer.setLive(text.slice(0, typed));
            } else {
                this.#stopTyping();
                this.#buffer.commitLive(text);
                this.#drain();
            }
            this.#render();
        }, CHAR_INTERVAL_MS);
    }

    #stopTyping() {
        clearInterval(this.#typingTimer);
        this.#typingTimer = null;
    }

    #render() {
        const lines = this.#buffer.visible();
        this.#rows.forEach((row, i) => {
            const line = lines[i] ?? "";
            if (line !== this.#shown[i]) {
                this.#shown[i] = line;
                row.textContent = line;
            }
        });
    }
}
