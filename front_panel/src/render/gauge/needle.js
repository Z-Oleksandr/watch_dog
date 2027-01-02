import { NeedleGlide } from "./needle_glide.js";

const MOVE_MS = 600;
const SWEEP_UP_MS = 1035;
const SWEEP_DOWN_MS = 1265;
/** In a glide, a pause between two frames, as in a hidden tab, counts as this much. */
const PAUSE_MS = 50;
/**
 * Pauses bridged like this after a change of the range. On a page that is slow
 * throughout every frame is a pause, and the needle would fall behind.
 */
const MAX_PAUSES = 3;

/** The number at `share` of the way, and exactly `to` at the end of it. */
function between(from, to, share) {
    return share < 1 ? from + (to - from) * share : to;
}

/**
 * Where the needle of a dial stands and which value the digits below it show.
 * Both move quickly to a new value; the needle stops at the end of the dial,
 * the digits do not. When the range of the dial changes, the needle glides and
 * the digits show the value at once.
 */
export class Needle {
    #min;
    #max;
    #place = 0;
    #value;
    #target;
    #move = null;
    #glide = null;
    #frameAt = null;
    #pausesLeft = 0;
    /** In dials per millisecond, over the last frame. */
    #speed = 0;

    /**
     * @param {number} min
     * @param {number} max
     */
    constructor(min, max) {
        this.#min = min;
        this.#max = max;
        this.#value = min;
        this.#target = min;
    }

    /** Share of the dial, 0 to 1, at which the needle stands. */
    get place() {
        return this.#place;
    }

    /** The value to show in digits. */
    get value() {
        return this.#value;
    }

    /** The value last asked for. */
    get target() {
        return this.#target;
    }

    get isMoving() {
        return Boolean(this.#move || this.#glide);
    }

    clamp(value) {
        return Math.min(this.#max, Math.max(this.#min, value));
    }

    /** Stands at `value` at once. */
    jumpTo(value) {
        this.#target = value;
        this.#value = value;
        this.#place = this.#placeOf(value);
        this.#move = null;
        this.#glide = null;
    }

    /** Moves to `value`; a glide in progress goes on to it instead. */
    moveTo(value) {
        this.#target = value;
        if (this.#glide) {
            this.#value = value;
            this.#glideToTarget();
            return;
        }
        this.#move = {
            from: this.#value,
            to: value,
            fromPlace: this.#place,
            start: performance.now(),
            duration: MOVE_MS,
        };
    }

    /** Once to the end of the dial and back. */
    sweep() {
        this.#glide = null;
        this.#move = {
            from: this.#min,
            to: this.#max,
            fromPlace: 0,
            start: performance.now(),
            duration: SWEEP_UP_MS,
            then: { from: this.#max, to: this.#min, fromPlace: 1, duration: SWEEP_DOWN_MS },
        };
    }

    /** Changes the end of the dial and glides to the same value on the new scale. */
    rescale(max) {
        this.#max = max;
        this.#value = this.#target;
        this.#move = null;
        this.#pausesLeft = MAX_PAUSES;
        this.#glideToTarget();
    }

    /** Advances to the animation frame at `now`. */
    step(now) {
        const before = this.#place;
        const elapsed = this.#frameAt === null ? 0 : Math.max(0, now - this.#frameAt);
        if (this.#glide) {
            this.#stepGlide(elapsed);
        } else if (this.#move) {
            this.#stepMove(now);
        }
        const way = this.#place - before;
        this.#speed = this.isMoving && elapsed > 0 ? way / elapsed : 0;
        this.#frameAt = this.isMoving ? now : null;
    }

    /** A frame can carry a time from just before the start; it must not move the needle back. */
    #stepMove(now) {
        const { from, to, fromPlace, start, duration, then } = this.#move;
        const p = Math.min(1, Math.max(0, (now - start) / duration));
        const eased = 1 - Math.pow(1 - p, 3);
        this.#value = between(from, to, eased);
        this.#place = between(fromPlace, this.#placeOf(to), eased);
        if (p >= 1) {
            this.#move = then ? { start: now, ...then } : null;
        }
    }

    #stepGlide(elapsed) {
        this.#place = this.#glide.advance(this.#bridgePause(elapsed));
        if (this.#glide.isDone) {
            this.#glide = null;
        }
    }

    #bridgePause(elapsed) {
        if (elapsed <= PAUSE_MS || this.#pausesLeft === 0) {
            return elapsed;
        }
        this.#pausesLeft -= 1;
        return PAUSE_MS;
    }

    /** Goes on from the present place and speed, unless already on the way there. */
    #glideToTarget() {
        const place = this.#placeOf(this.#target);
        if (this.#glide?.target !== place) {
            this.#glide = new NeedleGlide(this.#place, this.#speed, place);
        }
    }

    /** Where the needle belongs for `value`. */
    #placeOf(value) {
        return (this.clamp(value) - this.#min) / (this.#max - this.#min || 1);
    }
}
