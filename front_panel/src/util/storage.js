import { log } from "./logger.js";

/**
 * A yes/no setting remembered by this browser.
 * @param {string} key
 * @returns {boolean | null} null when nothing is stored or storage is blocked
 */
export function readFlag(key) {
    try {
        const stored = localStorage.getItem(key);
        return stored === null ? null : stored === "1";
    } catch {
        return null;
    }
}

/**
 * @param {string} key
 * @param {boolean} value
 */
export function writeFlag(key, value) {
    try {
        localStorage.setItem(key, value ? "1" : "0");
    } catch (err) {
        log.debug("storage", "could not remember a setting", { key, err });
    }
}
