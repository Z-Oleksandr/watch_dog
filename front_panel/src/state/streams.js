import { FIRST_STREAM_CHANNEL } from "../protocol/channels.js";

/**
 * Tracks which container output streams the panel has asked for, keyed by
 * their channel. A container is known by its name, because its index changes
 * from list to list. Its stream stays registered while the window is open, also
 * without a connection, so that the next request continues there. No channel is
 * given out twice, so that late lines and the late end of a closed stream
 * cannot reach a newer one.
 */
export class StreamRegistry {
    #streams = new Map();
    #names = new Map();
    #nextChannel = FIRST_STREAM_CHANNEL;

    /** @param {Record<string, string>} list  Container index -> name, as sent by the engine. */
    setContainerNames(list) {
        this.#names = new Map(Object.entries(list).map(([index, name]) => [Number(index), name]));
    }

    get containerCount() {
        return this.#names.size;
    }

    /** @returns {Array<[number, string]>} sorted by index */
    containers() {
        return [...this.#names.entries()].sort((a, b) => a[0] - b[0]);
    }

    /**
     * Registers a stream for a container and returns its channel: a new one, or
     * the one the container already has.
     * @param {number} index  Position in the last list of containers.
     */
    open(index) {
        const name = this.#names.get(index) ?? `container ${index}`;
        for (const [channel, streamName] of this.#streams) {
            if (streamName === name) {
                return channel;
            }
        }
        const channel = this.#nextChannel++;
        this.#streams.set(channel, name);
        return channel;
    }

    close(channel) {
        return this.#streams.delete(channel);
    }

    has(channel) {
        return this.#streams.has(channel);
    }

    nameFor(channel) {
        return this.#streams.get(channel) ?? null;
    }

    get size() {
        return this.#streams.size;
    }

    channels() {
        return [...this.#streams.keys()];
    }
}
