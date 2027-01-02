import { DecoGauge } from "../../render/gauge/deco_gauge.js";
import { getTheme } from "../../util/theme.js";

const KBIT_PER_KB = 8;
const GIGABIT = 1000;
const LARGEST = 10_000;
/** Ends of the dial in Mbit/s, one of which fits the present traffic. */
const RANGES = Object.freeze([10, 100, GIGABIT, LARGEST]);
/** A full line measures slightly over its nominal rate, which must not widen its dial. */
const HEADROOM = 1.1;
/** The dial narrows once this much time has fitted a smaller range. */
const COOLDOWN_MS = 30_000;
/** Readings further apart than this say nothing about the time between them. */
const MAX_READING_GAP_MS = 5000;
/** What an engine without `network_interval_ms` counts over. */
const DEFAULT_INTERVAL_MS = 1000;
/** Rates from here on are shown without a decimal; below it `toFixed(1)` cannot reach 10.0. */
const WHOLE_NUMBERS_FROM_MBIT = 9.95;
/** What both dials show during the net gauge test, in Mbit/s. */
const TEST = Object.freeze({ range: GIGABIT, mbit: 950 });

/** @param {number} mbit */
export function formatRate(mbit) {
    return mbit < WHOLE_NUMBERS_FROM_MBIT ? mbit.toFixed(1) : String(Math.round(mbit));
}

/** The options of a dial that ends at `max`, in one colour: no rate is a fault. */
function rangeOptions(max) {
    return {
        zones: [{ from: 0, to: max, color: getTheme().emerald }],
        formatTick: (mbit) => (max > GIGABIT && mbit > 0 ? `${mbit / 1000}k` : String(mbit)),
    };
}

/**
 * A dial for a transfer rate in Mbit/s whose range follows the traffic. It
 * widens at once, and narrows after `COOLDOWN_MS` to the range that fits the
 * highest rate of that time.
 */
export class NetworkGauge extends DecoGauge {
    #range = RANGES[0];
    /** For every range, when a rate last went beyond its end. */
    #lastBeyond = RANGES.map(() => 0);
    #lastReadingAt = -Infinity;
    #wasBeyondGigabit = false;

    /**
     * @param {HTMLElement} root
     * @param {string} label
     */
    constructor(root, label) {
        super(root, {
            label,
            unit: "Mb/s",
            format: formatRate,
            max: RANGES[0],
            ...rangeOptions(RANGES[0]),
        });
    }

    /**
     * Shows the traffic of a stats frame, or the test rate while `isTesting`.
     * The range follows the traffic in both cases.
     * @param {number} kilobytes
     * @param {{ intervalMs?: number, isTesting?: boolean }} [options]  The time
     *     over which the kilobytes were counted.
     */
    showTraffic(kilobytes, { intervalMs = DEFAULT_INTERVAL_MS, isTesting = false } = {}) {
        const mbit = (kilobytes * KBIT_PER_KB) / intervalMs;
        this.#follow(mbit);
        this.#show(isTesting ? TEST : { range: this.#range, mbit });
    }

    /** Back to zero on the smallest range, as after a lost connection. */
    reset() {
        this.#range = RANGES[0];
        this.#wasBeyondGigabit = false;
        this.#show({ range: this.#range, mbit: 0 });
    }

    #show({ range, mbit }) {
        if (this.maxValue !== range) {
            this.setMax(range, rangeOptions(range));
        }
        this.set(mbit);
    }

    #follow(mbit) {
        const now = performance.now();
        const hasGap = now - this.#lastReadingAt > MAX_READING_GAP_MS;
        this.#lastReadingAt = now;
        this.#lastBeyond = this.#lastBeyond.map((at, i) => (hasGap || mbit > RANGES[i] ? now : at));
        const needed = this.#rangeFor(mbit);
        const rested = RANGES.find((_, i) => now - this.#lastBeyond[i] >= COOLDOWN_MS);
        if (needed > this.#range) {
            this.#range = needed;
        } else if (rested < this.#range) {
            this.#range = rested;
        }
    }

    /**
     * The smallest range with room for a rate. The largest one needs two rates
     * in a row, because without `network_interval_ms` a late frame reads too high.
     */
    #rangeFor(mbit) {
        const isBeyondGigabit = mbit > GIGABIT * HEADROOM;
        const isConfirmed = isBeyondGigabit && this.#wasBeyondGigabit;
        this.#wasBeyondGigabit = isBeyondGigabit;
        if (isBeyondGigabit) {
            return isConfirmed ? LARGEST : GIGABIT;
        }
        return RANGES.find((range) => mbit <= range * HEADROOM);
    }
}
