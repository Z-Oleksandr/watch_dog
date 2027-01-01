import { log } from "../../util/logger.js";
import { ContainerOutputPortal } from "./portal.js";

/**
 * Creates, stacks, minimizes and closes container windows, one per channel.
 * They live in a layer over the page, which exists while any window is open.
 * Closing notifies the owner (which tells the engine to stop the stream).
 */
export class PortalManager {
    #portals = new Map();
    /** All windows from back to front. The DOM order stays, or a raised log would lose its place. */
    #stack = [];
    #minimized = [];
    #onClosed;
    #layer = null;
    #resizeObserver = null;

    /** @param {{ onClosed: (channel: number) => void }} callbacks */
    constructor({ onClosed }) {
        this.#onClosed = onClosed;
    }

    get size() {
        return this.#portals.size;
    }

    has(channel) {
        return this.#portals.has(channel);
    }

    get(channel) {
        return this.#portals.get(channel) ?? null;
    }

    /** Returns the existing portal for a channel or creates one, in front of the others. */
    open(channel, name) {
        let portal = this.#portals.get(channel);
        if (!portal) {
            this.#openLayer();
            portal = new ContainerOutputPortal(channel, name, {
                layer: this.#layer,
                area: this.#area(),
                step: this.#freeStep(),
                onActivate: (p) => this.#raise(p),
                onMinimize: (p) => this.#minimize(p),
                onRestore: (p) => this.#restore(p),
                onClose: (p) => this.close(p.channel),
            });
            this.#portals.set(channel, portal);
            this.#raise(portal);
        }
        return portal;
    }

    /**
     * Brings the window of a channel back to the front after its output was
     * requested again. Without a window nothing happens: it opens with the first
     * line.
     */
    show(channel) {
        const portal = this.#portals.get(channel);
        if (!portal) {
            return;
        }
        portal.expectRepeat();
        this.#restore(portal);
        this.#raise(portal);
    }

    /** Call when the connection was lost, which ends every stream. */
    loseStreams() {
        this.#portals.forEach((portal) => portal.loseStream());
    }

    close(channel) {
        const portal = this.#portals.get(channel);
        if (!portal) {
            return false;
        }
        this.#remove(portal);
        log.info("portals", "closed", { channel });
        this.#onClosed(channel);
        return true;
    }

    closeAll() {
        for (const channel of [...this.#portals.keys()]) {
            this.close(channel);
        }
    }

    #remove(portal) {
        this.#forgetMinimized(portal);
        this.#stack = this.#stack.filter((p) => p !== portal);
        this.#portals.delete(portal.channel);
        portal.destroy();
        if (this.#portals.size === 0) {
            this.#closeLayer();
        }
    }

    #openLayer() {
        if (this.#layer) {
            return;
        }
        this.#layer = document.createElement("div");
        this.#layer.className = "portal-layer";
        document.body.appendChild(this.#layer);
        if (globalThis.ResizeObserver) {
            this.#resizeObserver = new ResizeObserver(() => {
                const area = this.#area();
                this.#portals.forEach((portal) => portal.setArea(area));
            });
            this.#resizeObserver.observe(this.#layer);
        }
    }

    #closeLayer() {
        this.#resizeObserver?.disconnect();
        this.#resizeObserver = null;
        this.#layer.remove();
        this.#layer = null;
    }

    #area() {
        return { width: this.#layer.clientWidth, height: this.#layer.clientHeight };
    }

    /** The lowest step no open window started from, so that the place of a closed one is used again. */
    #freeStep() {
        const taken = new Set([...this.#portals.values()].map((portal) => portal.step));
        let step = 0;
        while (taken.has(step)) {
            step += 1;
        }
        return step;
    }

    #raise(portal) {
        if (this.#stack.at(-1) === portal) {
            return;
        }
        this.#stack = [...this.#stack.filter((p) => p !== portal), portal];
        this.#stack.forEach((p, i) => p.setStackPosition(i + 1));
    }

    #minimize(portal) {
        if (!this.#minimized.includes(portal)) {
            this.#minimized.push(portal);
        }
        portal.minimize(this.#minimized.indexOf(portal));
    }

    #restore(portal) {
        portal.restore();
        this.#forgetMinimized(portal);
    }

    #forgetMinimized(portal) {
        this.#minimized = this.#minimized.filter((p) => p !== portal);
        this.#minimized.forEach((p, slot) => p.minimize(slot));
    }
}
