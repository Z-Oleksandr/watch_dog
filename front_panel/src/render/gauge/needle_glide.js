/** Duration of a glide that starts at rest. */
const GLIDE_MS = 900;
/** Top speed of a glide across the whole dial, in dials per millisecond. */
const TOP_SPEED = 1.5 / GLIDE_MS;
/**
 * How far a needle may carry on before it turns round, as a share of the dial's
 * 270 degrees. The estimate in `durationOf` falls short by about a tenth, so
 * this keeps the swing within 15 degrees.
 */
const MAX_SWING = 13 / 270;

function clamp(value, low, high) {
    return Math.min(high, Math.max(low, value));
}

/**
 * Time for a glide over `way` that begins with `speed`: short enough that the
 * needle does not run past its target, nor swing too far if it has to turn.
 */
function durationOf(way, speed) {
    const distance = Math.abs(way);
    const toStop = 3 * distance;
    const toTurn = 4 * MAX_SWING + Math.sqrt(16 * MAX_SWING ** 2 + 12 * MAX_SWING * distance);
    const limit = way * speed < 0 ? Math.min(toStop, toTurn) : toStop;
    return speed === 0 ? GLIDE_MS : Math.min(GLIDE_MS, limit / Math.abs(speed));
}

/**
 * The way of a needle to its place on a changed scale: a cubic curve that takes
 * up the speed the needle has and ends at rest. Places are shares of the dial,
 * 0 to 1, so that they mean the same on every scale.
 */
export class NeedleGlide {
    #from;
    #speed;
    #target;
    #duration;
    #elapsed = 0;

    /**
     * @param {number} from
     * @param {number} speed  Dials per millisecond; cut to the top speed of a glide.
     * @param {number} target
     */
    constructor(from, speed, target) {
        this.#from = from;
        this.#speed = clamp(speed, -TOP_SPEED, TOP_SPEED);
        this.#target = target;
        this.#duration = durationOf(target - from, this.#speed);
    }

    get target() {
        return this.#target;
    }

    get isDone() {
        return this.#elapsed >= this.#duration;
    }

    /**
     * Moves on by `ms` milliseconds.
     * @param {number} ms
     * @returns {number} the place of the needle
     */
    advance(ms) {
        this.#elapsed += ms;
        if (this.isDone) {
            return this.#target;
        }
        const t = this.#elapsed / this.#duration;
        const carried = this.#speed * this.#duration * t * (1 - t) ** 2;
        const covered = (this.#target - this.#from) * t * t * (3 - 2 * t);
        return clamp(this.#from + carried + covered, 0, 1);
    }
}
