/**
 * Where container windows stand and how large they are. Pure functions over
 * rectangles in the area the windows live in.
 * @typedef {{ width: number, height: number }} Size
 * @typedef {{ left: number, top: number, width: number, height: number }} Rect
 */

const START = Object.freeze({
    left: 100,
    top: 100,
    widthShare: 0.3,
    heightShare: 0.4,
    minWidth: 360,
    minHeight: 240,
    maxHeight: 400,
    /** Room left, on both sides together, by a window that would otherwise fill the area. */
    margin: 16,
});
/** Each further window starts this much lower and to the right, so that all headers show. */
const STEP_PX = 28;
const STEPS = 6;

const MINIMIZED = Object.freeze({ width: 246, height: 48, gap: 4 });

function clamp(value, low, high) {
    return Math.max(low, Math.min(value, high));
}

/**
 * The wanted rectangle of a new window.
 * @param {Size} area
 * @param {number} step  How many windows it is shifted past.
 * @returns {Rect}
 */
export function startRect(area, step) {
    const shift = (step % STEPS) * STEP_PX;
    const width = Math.max(START.minWidth, area.width * START.widthShare);
    const height = clamp(area.height * START.heightShare, START.minHeight, START.maxHeight);
    const size = {
        width: Math.min(width, area.width - START.margin),
        height: Math.min(height, area.height - START.margin),
    };
    return {
        left: Math.min(START.left + shift, area.width - size.width - START.margin / 2),
        top: Math.min(START.top + shift, area.height - size.height - START.margin / 2),
        ...size,
    };
}

/**
 * The part of a wanted rectangle's size and place that the area allows. The
 * area wins over the minimum size.
 * @param {Rect} rect
 * @param {Size} area
 * @param {Size} min
 * @returns {Rect}
 */
export function fitInto(rect, area, min) {
    const width = Math.min(Math.max(rect.width, min.width), area.width);
    const height = Math.min(Math.max(rect.height, min.height), area.height);
    return {
        left: clamp(rect.left, 0, area.width - width),
        top: clamp(rect.top, 0, area.height - height),
        width,
        height,
    };
}

/**
 * What changes in a shown rectangle when the pointer moves by `dx`, `dy`. Each
 * returns only the sides it touches, so that the others keep their wanted
 * values. `area` and `min` bound the size; `fitInto` bounds the place.
 * @type {Record<string, (shown: Rect, dx: number, dy: number, area: Size, min: Size) => Partial<Rect>>}
 */
export const RESHAPE = Object.freeze({
    move: (shown, dx, dy, area) => ({
        left: clamp(shown.left + dx, 0, area.width - shown.width),
        top: clamp(shown.top + dy, 0, area.height - shown.height),
    }),
    right: (shown, dx, _dy, area, min) => ({
        left: shown.left,
        width: sizeWithin(shown.width + dx, min.width, area.width - shown.left),
    }),
    bottom: (shown, _dx, dy, area, min) => ({
        top: shown.top,
        height: sizeWithin(shown.height + dy, min.height, area.height - shown.top),
    }),
    corner: (shown, dx, dy, area, min) => ({
        ...RESHAPE.right(shown, dx, dy, area, min),
        ...RESHAPE.bottom(shown, dx, dy, area, min),
    }),
});

function sizeWithin(size, min, room) {
    return Math.min(Math.max(size, min), room);
}

/**
 * The place of a minimized window: side by side from the lower left, with the
 * next row above a full one.
 * @param {number} slot
 * @param {Size} area
 * @returns {Rect}
 */
export function minimizedRect(slot, area) {
    const { gap, height } = MINIMIZED;
    const width = Math.min(MINIMIZED.width, area.width - 2 * gap);
    const columns = Math.max(1, Math.floor((area.width - gap) / (width + gap)));
    const row = Math.floor(slot / columns);
    return {
        left: gap + (slot % columns) * (width + gap),
        top: area.height - (row + 1) * (height + gap),
        width,
        height,
    };
}
