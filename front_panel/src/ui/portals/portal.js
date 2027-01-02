import { hasTouch, isMainButtonDown } from "../../util/device.js";
import { formatLogTimestamp, stripAnsi } from "../../util/format.js";
import { LogView } from "./log_view.js";
import { RESHAPE, fitInto, minimizedRect, startRect } from "./portal_geometry.js";

/** Smallest size: about five lines of log between the header and the strip with the grip. */
const MIN_SIZE = Object.freeze({ width: 240, height: 140 });
/** With touch, header and strip are taller, to hold targets of 44 px. */
const MIN_SIZE_TOUCH = Object.freeze({ width: 240, height: 185 });

const KEY_STEP_PX = 20;
const KEY_MOVES = Object.freeze({
    ArrowLeft: [-KEY_STEP_PX, 0],
    ArrowRight: [KEY_STEP_PX, 0],
    ArrowUp: [0, -KEY_STEP_PX],
    ArrowDown: [0, KEY_STEP_PX],
});

/**
 * @typedef {object} PortalOptions
 * @property {HTMLElement} layer  Element the window lives in.
 * @property {import("./portal_geometry.js").Size} area  Size of the layer.
 * @property {number} step  How many windows it starts shifted past.
 * @property {(portal: ContainerOutputPortal) => void} onActivate  Pressed or focused.
 * @property {(portal: ContainerOutputPortal) => void} onMinimize
 * @property {(portal: ContainerOutputPortal) => void} onRestore
 * @property {(portal: ContainerOutputPortal) => void} onClose
 */

/**
 * A window showing one container's output, which can be moved, resized and
 * minimized. It remembers the rectangle the user wants and shows as much of it
 * as the area allows. Owns its DOM and its listeners; `destroy()` releases
 * everything.
 */
export class ContainerOutputPortal {
    #abort = new AbortController();
    #log;
    #area;
    #wanted;
    #minSize = hasTouch() ? MIN_SIZE_TOUCH : MIN_SIZE;
    /** Slot among the minimized windows; null while the window is open. */
    #slot = null;
    /** The running move or resize. */
    #gesture = null;
    #lastTimestamp = "";
    #mayRepeat = false;
    #hasLostStream = false;

    /**
     * @param {number} channel
     * @param {string} name
     * @param {PortalOptions} options
     */
    constructor(channel, name, options) {
        this.channel = channel;
        this.name = name;
        this.step = options.step;
        this.#area = options.area;
        this.#wanted = startRect(options.area, options.step);
        this.#build();
        this.#listen(options);
        this.#layOut();
        options.layer.appendChild(this.root);
    }

    get hidden() {
        return this.#slot !== null;
    }

    /** Appends a raw engine log line, formatted as `[time] => message`. */
    addLine(rawLine) {
        const [timestamp, ...rest] = rawLine.split(" ");
        if (this.#hasLostStream || (this.#mayRepeat && timestamp <= this.#lastTimestamp)) {
            this.#log.clear();
        }
        this.#hasLostStream = false;
        this.#mayRepeat = false;
        this.#lastTimestamp = timestamp;
        this.#log.add(`[${formatLogTimestamp(timestamp)}] => ${stripAnsi(rest.join(" "))}`);
    }

    /**
     * Call when the output was requested again. The engine ignores that while
     * the stream runs, but otherwise sends the last lines anew. Which of the two
     * it was shows in the next line: one that is not newer than the last
     * begins a repeat, and the log starts over.
     */
    expectRepeat() {
        this.#mayRepeat = true;
    }

    /**
     * Call when the connection was lost. The next line then belongs to a new
     * stream, and the log starts over, because lines may be missing in between.
     */
    loseStream() {
        this.#hasLostStream = true;
    }

    /** @param {import("./portal_geometry.js").Size} area */
    setArea(area) {
        this.#area = area;
        this.#keepingPlace(() => this.#layOut());
    }

    /** @param {number} position  Place in the stack of windows, 1 at the back. */
    setStackPosition(position) {
        this.root.style.zIndex = String(position);
    }

    /** @param {number} slot  Position among minimized windows. */
    minimize(slot) {
        if (!this.hidden) {
            this.#gesture = null;
            this.#log.conceal();
        }
        this.#slot = slot;
        this.root.classList.add("portal--minimized");
        this.minButton.setAttribute("aria-label", "Restore");
        this.#layOut();
    }

    restore() {
        if (!this.hidden) {
            return;
        }
        this.#slot = null;
        this.root.classList.remove("portal--minimized");
        this.minButton.setAttribute("aria-label", "Minimize");
        this.#layOut();
        this.#log.reveal();
    }

    destroy() {
        this.#abort.abort();
        this.#log.destroy();
        this.root.remove();
    }

    #build() {
        this.root = document.createElement("div");
        this.root.id = `portal${this.channel}`;
        this.root.className = "portal";
        this.root.setAttribute("role", "dialog");
        this.root.setAttribute("aria-label", `Output of ${this.name}`);

        this.header = document.createElement("div");
        this.header.className = "portal-header";
        const title = document.createElement("p");
        title.textContent = this.name;
        title.title = this.name;
        const controls = document.createElement("div");
        controls.className = "portal-controls";
        this.minButton = this.#button("portal-btn", "Minimize", "_");
        this.closeButton = this.#button("portal-btn", "Close", "X");
        controls.append(this.minButton, this.closeButton);
        this.header.append(title, controls);

        this.#log = new LogView(`Log lines of ${this.name}`);
        this.rightEdge = this.#edge("right");
        this.bottomEdge = this.#edge("bottom");
        this.grip = this.#button("portal-grip", "Resize with the arrow keys");
        this.root.append(
            this.header,
            this.#log.element,
            this.rightEdge,
            this.bottomEdge,
            this.grip
        );
    }

    #button(className, label, text = "") {
        const button = document.createElement("button");
        button.type = "button";
        button.className = className;
        button.textContent = text;
        button.setAttribute("aria-label", label);
        return button;
    }

    #edge(side) {
        const edge = document.createElement("div");
        edge.className = `portal-edge portal-edge--${side}`;
        return edge;
    }

    #listen({ onActivate, onMinimize, onRestore, onClose }) {
        const { signal } = this.#abort;
        const on = (target, type, handler) => target.addEventListener(type, handler, { signal });

        on(this.root, "pointerdown", () => onActivate(this));
        on(this.root, "focusin", () => onActivate(this));
        on(this.minButton, "click", () => (this.hidden ? onRestore(this) : onMinimize(this)));
        on(this.closeButton, "click", () => onClose(this));

        on(this.header, "pointerdown", (e) => {
            if (!this.hidden && !e.target.closest("button")) {
                this.#startGesture(e, RESHAPE.move);
            }
        });
        on(this.rightEdge, "pointerdown", (e) => this.#startGesture(e, RESHAPE.right));
        on(this.bottomEdge, "pointerdown", (e) => this.#startGesture(e, RESHAPE.bottom));
        for (const handle of [this.header, this.rightEdge, this.bottomEdge]) {
            on(handle, "mousedown", (e) => this.#preventSelection(e));
        }
        on(this.grip, "pointerdown", (e) => this.#startGesture(e, RESHAPE.corner));
        on(this.grip, "click", () => this.grip.focus());
        on(this.grip, "keydown", (e) => this.#onGripKey(e));
        on(document, "pointermove", (e) => this.#onPointerMove(e));
        on(document, "pointerup", (e) => this.#endGesture(e));
        on(document, "pointercancel", (e) => this.#endGesture(e));
    }

    #shown() {
        return fitInto(this.#wanted, this.#area, this.#minSize);
    }

    #layOut() {
        const rect = this.hidden ? minimizedRect(this.#slot, this.#area) : this.#shown();
        for (const [side, value] of Object.entries(rect)) {
            this.root.style[side] = `${value}px`;
        }
    }

    #keepingPlace(change) {
        const place = this.#log.notePlace();
        change();
        this.#log.showPlace(place);
    }

    #reshape(reshape, from, dx, dy) {
        Object.assign(this.#wanted, reshape(from, dx, dy, this.#area, this.#minSize));
        this.#layOut();
    }

    /** One pointer at a time. The reading place is noted once, so that it cannot drift. */
    #startGesture(event, reshape) {
        if (this.#gesture || event.button !== 0) {
            return;
        }
        this.#gesture = {
            reshape,
            pointerId: event.pointerId,
            x: event.clientX,
            y: event.clientY,
            from: this.#shown(),
            place: this.#log.notePlace(),
        };
    }

    /** Also ends a gesture whose release was lost, for example outside the page. */
    #onPointerMove(event) {
        const gesture = this.#gesture;
        if (!gesture || event.pointerId !== gesture.pointerId) {
            return;
        }
        if (!isMainButtonDown(event)) {
            this.#endGesture(event);
            return;
        }
        const { reshape, from, x, y, place } = gesture;
        this.#reshape(reshape, from, event.clientX - x, event.clientY - y);
        this.#log.showPlace(place);
    }

    #endGesture(event) {
        if (this.#gesture && event.pointerId === this.#gesture.pointerId) {
            this.#gesture = null;
        }
    }

    /**
     * Safari would select the text a window is dragged across and scroll it,
     * which stops a log from following. It does not do so for the grip, a button.
     */
    #preventSelection(event) {
        if (this.#gesture) {
            event.preventDefault();
        }
    }

    #onGripKey(event) {
        const move = KEY_MOVES[event.key];
        if (!move) {
            return;
        }
        event.preventDefault();
        this.#keepingPlace(() => this.#reshape(RESHAPE.corner, this.#shown(), ...move));
    }
}
