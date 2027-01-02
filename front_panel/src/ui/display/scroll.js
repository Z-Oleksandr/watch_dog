/** How far the wheel or a finger moves for each line, in row heights. */
const ROWS_PER_LINE = 1.2;

/**
 * Wheel and touch scrolling over the teleprinter. Returns a disposer.
 * @param {HTMLElement} root
 * @param {import("./display.js").Display} display
 * @param {{ isActive?: () => boolean }} [options]  Whether the lines are shown. While
 *   something else is, the browser scrolls as usual.
 */
export function attachDisplayScroll(root, display, { isActive = () => true } = {}) {
    const abort = new AbortController();
    const { signal } = abort;
    const lineDistance = () => display.rowHeight * ROWS_PER_LINE;
    let wheelOffset = 0;
    let touchStartY = 0;
    let touchOffset = 0;

    /** Whole lines in a distance, none while the row height is unknown. */
    function linesIn(distance) {
        return Math.trunc(distance / lineDistance()) || 0;
    }

    function scrollLines(lines) {
        for (let i = 0; i < Math.abs(lines); i++) {
            if (lines < 0) {
                display.scrollUp();
            } else {
                display.scrollDown();
            }
        }
    }

    root.addEventListener(
        "wheel",
        (event) => {
            if (!isActive()) return;
            event.preventDefault();
            wheelOffset += event.deltaY;
            const lines = linesIn(wheelOffset);
            if (lines !== 0) {
                scrollLines(lines);
                wheelOffset -= lines * lineDistance();
            }
        },
        { signal, passive: false }
    );

    root.addEventListener(
        "touchstart",
        (event) => {
            touchStartY = event.touches[0].clientY;
            touchOffset = 0;
        },
        { signal, passive: true }
    );

    root.addEventListener(
        "touchmove",
        (event) => {
            if (!isActive()) return;
            event.preventDefault();
            const y = event.touches[0].clientY;
            touchOffset += touchStartY - y;
            touchStartY = y;
            const lines = linesIn(touchOffset);
            if (lines !== 0) {
                scrollLines(lines);
                touchOffset -= lines * lineDistance();
            }
        },
        { signal, passive: false }
    );

    return () => abort.abort();
}
