/** Maximum lines retained for scrolling back through the teleprinter. */
export const BUFFER_LIMIT = 42;

/**
 * What the teleprinter shows: a backlog of at most BUFFER_LIMIT lines, an
 * optional live line below them that is still changing (being typed, or a
 * choice being edited), and a window of `rows` lines over both.
 *
 * The window is placed by the number of lines hidden below it, so its bottom
 * line stays put when the row count changes.
 */
export class LineBuffer {
    #lines = [];
    #live = null;
    #rows;
    #below = 0;

    /** @param {number} rows  Visible row count of the display. */
    constructor(rows) {
        this.#rows = Math.max(1, rows);
    }

    /** Lines in the backlog, without the live line. */
    get length() {
        return this.#lines.length;
    }

    get isScrolling() {
        return this.#below > 0;
    }

    addLine(text) {
        this.#lines.push(text);
        if (this.#lines.length > BUFFER_LIMIT) {
            this.#lines.shift();
            if (this.#below > this.#fullWindowLimit()) {
                this.#below -= 1;
            }
        }
    }

    /** Sets the live line, replacing the previous one. */
    setLive(text) {
        this.#live = text;
    }

    /** Moves the live line into the backlog, with `text` as its final wording. */
    commitLive(text) {
        this.#live = null;
        this.addLine(text);
    }

    /**
     * Moves the window up a line, normally until the oldest line is its first.
     * @param {boolean} [isTopHidden]  Whether wrapped lines leave no room for the
     *     first line of the window. It then moves on, showing fewer lines.
     * @returns {boolean} whether the window moved
     */
    oneUp(isTopHidden = false) {
        const limit = isTopHidden ? this.#all().length - 1 : this.#fullWindowLimit();
        if (this.#below >= limit) {
            return false;
        }
        this.#below += 1;
        return true;
    }

    /** @returns {boolean} whether the window moved */
    oneDown() {
        if (this.#below === 0) {
            return false;
        }
        this.#below -= 1;
        return true;
    }

    backToTail() {
        this.#below = 0;
    }

    /** @param {number} rows */
    resize(rows) {
        this.#rows = Math.max(1, rows);
        this.#below = Math.min(this.#below, this.#fullWindowLimit());
    }

    empty() {
        this.#lines = [];
        this.#live = null;
        this.#below = 0;
    }

    /** @returns {string[]} the lines in the window, top first, at most `rows` */
    visible() {
        const all = this.#all();
        const end = all.length - this.#below;
        return all.slice(Math.max(0, end - this.#rows), end);
    }

    #all() {
        return this.#live === null ? this.#lines : [...this.#lines, this.#live];
    }

    /** How far the window can move up while it still shows `rows` lines. */
    #fullWindowLimit() {
        return Math.max(0, this.#all().length - this.#rows);
    }
}
