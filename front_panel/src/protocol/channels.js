/**
 * Container output streams are multiplexed over `data_type` values chosen by
 * the panel. The engine decodes a start request as `<index>99899<channel>`
 * (see `engine/src/docker_mon/stream_container.rs::get_index_and_channel`) and
 * then tags every log line of that container with `data_type: <channel>`.
 *
 * The index only says which container of the last list is meant: the engine
 * numbers the containers anew for every list. The channel therefore does not
 * depend on it. `StreamRegistry` hands the channels out, each one once.
 */

export const CHANNEL_SEPARATOR = "99899";

/** Well above every other `data_type`, see `DATA_TYPE` in `./messages.js`. */
export const FIRST_STREAM_CHANNEL = 1000;

/**
 * The numeric `message` for a `start_container_output` request.
 * @param {number} index
 * @param {number} channel
 */
export function encodeStreamRequest(index, channel) {
    assertNatural("container index", index);
    assertNatural("channel", channel);
    const encoded = Number(`${index}${CHANNEL_SEPARATOR}${channel}`);
    if (!Number.isSafeInteger(encoded)) {
        throw new RangeError(
            `container index ${index} on channel ${channel} does not encode to a safe integer`
        );
    }
    return encoded;
}

function assertNatural(what, value) {
    if (!Number.isInteger(value) || value < 0) {
        throw new RangeError(`${what} must be a non-negative integer, got ${value}`);
    }
}
