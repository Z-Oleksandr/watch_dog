import { prefersReducedMotion } from "../../util/device.js";
import { getTheme } from "../../util/theme.js";
import { animate, stopAnimating } from "./animator.js";
import { drawAuxReading, drawNeedle, percentZones } from "./drawing.js";
import { angleAt, drawFace } from "./face.js";
import { Needle } from "./needle.js";

const RESIZE_DEBOUNCE_MS = 100;
const MAX_DPR = 2;
const NO_READING = "--";

const registry = new Map();
const resizeObserver =
    globalThis.ResizeObserver &&
    new ResizeObserver((entries) => {
        for (const entry of entries) {
            const gauge = registry.get(entry.target);
            if (gauge) {
                gauge.queueResize();
            }
        }
    });

if (globalThis.document && document.fonts && document.fonts.ready) {
    document.fonts.ready.then(() => registry.forEach((gauge) => gauge.resize()));
}

const DEFAULT_OPTS = Object.freeze({
    label: "",
    unit: "",
    min: 0,
    max: 100,
    zones: null,
    majorTicks: 5,
    minorPerMajor: 4,
    format: (v) => Math.round(v),
    /** Wording of the numerals on the dial; null uses `format`. */
    formatTick: null,
    digital: true,
    /** The digital readout turns ruby once the shown value reaches this; null disables it. */
    alertAt: null,
});

/**
 * An Art Deco dial drawn on a canvas: the static face is rendered once per
 * resize to an offscreen layer; only the needle and readout redraw per frame.
 */
export class DecoGauge {
    #container;
    #canvas;
    #ctx;
    #staticLayer;
    #needle;
    #resizeTimer = null;
    #reducedMotion;
    #auxReading = null;
    #forcedAlert = false;
    #hasReading = true;

    constructor(container, opts = {}) {
        this.opts = { ...DEFAULT_OPTS, ...opts };
        if (!this.opts.zones) {
            this.opts.zones = percentZones(this.opts.max);
        }
        this.#reducedMotion = prefersReducedMotion();
        this.#container = container;
        container.classList.add("deco-gauge");
        container.setAttribute("role", "meter");
        container.setAttribute("aria-valuemin", String(this.opts.min));
        container.setAttribute("aria-valuemax", String(this.opts.max));
        if (this.opts.label) {
            container.setAttribute("aria-label", this.opts.label);
        }

        this.#canvas = document.createElement("canvas");
        this.#canvas.className = "deco-gauge-canvas";
        container.appendChild(this.#canvas);
        this.#ctx = this.#canvas.getContext("2d");
        this.#staticLayer = document.createElement("canvas");
        this.#needle = new Needle(this.opts.min, this.opts.max);

        registry.set(container, this);
        if (resizeObserver) {
            resizeObserver.observe(container);
        }
        this.resize();
    }

    get maxValue() {
        return this.opts.max;
    }

    get value() {
        return this.#needle.value;
    }

    /**
     * Moves the needle to `value`, at most to the end of the dial; the readout
     * shows the value itself. With null the needle rests at the start of the
     * dial and the readout says that there is no reading.
     * @param {number | null} value
     */
    set(value) {
        this.#hasReading = value !== null;
        const target = this.#hasReading ? value : this.opts.min;
        if (this.#reducedMotion) {
            this.#needle.jumpTo(target);
            this.#render();
        } else {
            this.#needle.moveTo(target);
            animate(this);
        }
        this.#announce();
    }

    sweep() {
        if (this.#reducedMotion) {
            return;
        }
        this.#needle.sweep();
        animate(this);
    }

    /**
     * Shows a small secondary reading above the hub (e.g. a drive temperature),
     * or clears it with null. `isLit` makes it glow. Redraws only on a change.
     * @param {{ text: string, alert: boolean, isLit?: boolean } | null} reading
     */
    setAuxReading(reading) {
        const current = this.#auxReading;
        const next = reading && {
            text: reading.text,
            alert: Boolean(reading.alert),
            isLit: Boolean(reading.isLit),
        };
        const isSame =
            current?.text === next?.text &&
            current?.alert === next?.alert &&
            current?.isLit === next?.isLit;
        if (isSame) {
            return;
        }
        this.#auxReading = next;
        if (!this.#needle.isMoving) {
            this.#render();
        }
    }

    /**
     * Whether the readout would be ruby when showing `value` (the `alertAt`
     * rule), so a cluster can mirror its members' alerts on the summary.
     * @param {number} value
     */
    isAlertAt(value) {
        return (
            this.opts.alertAt !== null &&
            this.opts.format(this.#needle.clamp(value)) >= this.opts.alertAt
        );
    }

    /**
     * Turns the readout ruby regardless of `alertAt`, e.g. for a summary whose
     * members each have their own threshold.
     * @param {boolean} isAlert
     */
    setForcedAlert(isAlert) {
        if (this.#forcedAlert === isAlert) {
            return;
        }
        this.#forcedAlert = isAlert;
        if (!this.#needle.isMoving) {
            this.#render();
        }
    }

    /**
     * Changes the range. The needle glides from where it stands to the same
     * value on the new scale. The readout shows that value meanwhile, not what
     * the needle passes.
     */
    setMax(max, { zones, majorTicks, format, formatTick } = {}) {
        this.opts.max = max;
        this.opts.zones = zones || percentZones(max);
        if (majorTicks) this.opts.majorTicks = majorTicks;
        if (format) this.opts.format = format;
        if (formatTick) this.opts.formatTick = formatTick;
        this.#container.setAttribute("aria-valuemax", String(max));
        this.#needle.rescale(max);
        this.#announce();
        this.#buildStatic();
        if (this.#reducedMotion) {
            this.#needle.jumpTo(this.#needle.target);
            this.#render();
        } else {
            animate(this);
        }
    }

    /** Changes what follows the value in the readout. Redraws only on a change. */
    setUnit(unit) {
        if (this.opts.unit === unit) {
            return;
        }
        this.opts.unit = unit;
        if (!this.#needle.isMoving) {
            this.#render();
        }
    }

    setLabel(label) {
        this.opts.label = label;
        this.#container.setAttribute("aria-label", label);
        this.#buildStatic();
        this.#render();
    }

    resize() {
        const dpr = Math.min(MAX_DPR, window.devicePixelRatio || 1);
        const w = this.#container.clientWidth;
        const h = this.#container.clientHeight;
        if (w === 0 || h === 0) return;
        this.#canvas.width = Math.round(w * dpr);
        this.#canvas.height = Math.round(h * dpr);
        this.#staticLayer.width = this.#canvas.width;
        this.#staticLayer.height = this.#canvas.height;
        this.#buildStatic();
        this.#render();
    }

    queueResize() {
        clearTimeout(this.#resizeTimer);
        this.#resizeTimer = setTimeout(() => this.resize(), RESIZE_DEBOUNCE_MS);
    }

    destroy() {
        clearTimeout(this.#resizeTimer);
        if (resizeObserver) {
            resizeObserver.unobserve(this.#container);
        }
        registry.delete(this.#container);
        stopAnimating(this);
        this.#canvas.remove();
        this.#container.classList.remove("deco-gauge");
        this.#container.removeAttribute("role");
    }

    /** Animator callback. */
    step(now) {
        this.#needle.step(now);
        if (!this.#needle.isMoving) {
            stopAnimating(this);
        }
        this.#render();
    }

    /**
     * Tells assistive technology the reading. Its number has to stay on the
     * dial, so a value beyond the dial is added as text.
     */
    #announce() {
        const value = this.#needle.target;
        const onDial = this.#needle.clamp(value);
        this.#container.removeAttribute("aria-valuetext");
        if (!this.#hasReading) {
            this.#container.removeAttribute("aria-valuenow");
            return;
        }
        this.#container.setAttribute("aria-valuenow", String(this.opts.format(onDial)));
        if (onDial !== value) {
            this.#container.setAttribute("aria-valuetext", this.#wording(value));
        }
    }

    #wording(value) {
        const unit = this.opts.unit ? ` ${this.opts.unit}` : "";
        return `${this.opts.format(value)}${unit}`;
    }

    #readout() {
        if (!this.#hasReading) {
            return NO_READING;
        }
        return this.#wording(this.#needle.value);
    }

    #buildStatic() {
        drawFace(this.#staticLayer, this.opts);
    }

    #render() {
        const theme = getTheme();
        const ctx = this.#ctx;
        const w = this.#canvas.width;
        const h = this.#canvas.height;
        const s = Math.min(w, h);
        if (s === 0) return;
        const cx = w / 2;
        const cy = h / 2;

        ctx.clearRect(0, 0, w, h);
        ctx.drawImage(this.#staticLayer, 0, 0);

        if (this.#auxReading) {
            drawAuxReading(ctx, cx, cy, s, this.#auxReading);
        }
        drawNeedle(ctx, cx, cy, s, angleAt(this.#needle.place));

        if (this.opts.digital) {
            const isAlert = this.#forcedAlert || this.isAlertAt(this.#needle.value);
            ctx.fillStyle = isAlert ? theme.ruby : theme.cream;
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.font = `500 ${Math.max(10, s * 0.075)}px ${theme.fontBody}`;
            ctx.fillText(this.#readout(), cx, cy + s * 0.255);
        }
    }
}
