/**
 * The one menu function that is running. It gets a signal when it begins and
 * checks it after every wait: once aborted, the operator has moved on, and the
 * buttons and the teleprinter belong to something else.
 */
export class Activity {
    #abort = new AbortController();

    /**
     * Ends the function before it.
     * @returns {AbortSignal} aborted when this function is left
     */
    begin() {
        this.end();
        this.#abort = new AbortController();
        return this.#abort.signal;
    }

    end() {
        this.#abort.abort();
    }
}
