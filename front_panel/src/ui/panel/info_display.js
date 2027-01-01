import { SYSTEM_INFO_FIELDS } from "../../protocol/messages.js";
import { formatSecondsToTime } from "../../util/format.js";

const COLUMN_COUNT = 2;

/**
 * The fields that get a row. The architecture is written after the system
 * name, so it has a row of its own only when there is no name to join.
 * @param {ReadonlyArray<string>} fields
 */
function shownFields(fields) {
    const joinsArchitecture = fields.includes("system_name");
    return fields.filter(
        (field) => field !== "data_type" && !(field === "cpu_arch" && joinsArchitecture)
    );
}

/** @param {object} data  A validated system info frame. */
function fieldText(data, field) {
    if (field === "uptime") {
        return formatSecondsToTime(data.uptime);
    }
    if (field === "system_name" && data.cpu_arch) {
        return `${data.system_name} (${data.cpu_arch})`;
    }
    return String(data[field]);
}

/**
 * The "specifications" plaque: a greeting until the boot reveal, then the
 * engine's system info in two columns as even as possible, in wire order. Its
 * height follows from the number of rows, which is known before the data is.
 */
export class InfoDisplay {
    #root;
    #greeting = null;
    #uptimeNode = null;
    #pending = null;
    #revealed = false;
    #renderedKey = null;

    /** @param {HTMLElement} root */
    constructor(root) {
        this.#root = root;
        this.#reserveRows(shownFields(SYSTEM_INFO_FIELDS).length);
        this.showGreeting();
    }

    showGreeting() {
        if (this.#greeting) {
            return;
        }
        const container = document.createElement("div");
        container.className = "displayGreetingContainer";
        const greeting = document.createElement("p");
        greeting.className = "displayGreeting";
        greeting.textContent = "WATCH_DOG";
        const sub = document.createElement("p");
        sub.className = "displayGreetingSub";
        sub.textContent = "SYSTEM MONITOR";
        container.append(greeting, sub);
        this.#root.appendChild(container);
        this.#greeting = container;
    }

    /** Called by the boot sequence once the panel may show real data. */
    reveal() {
        this.#revealed = true;
        if (this.#pending) {
            const data = this.#pending;
            this.#pending = null;
            this.#render(data);
        }
    }

    /** @param {object} data  A validated system info frame. */
    render(data) {
        if (this.#revealed) {
            this.#render(data);
        } else {
            this.#pending = data;
        }
    }

    updateUptime(seconds) {
        if (this.#uptimeNode) {
            this.#uptimeNode.textContent = formatSecondsToTime(seconds);
        }
    }

    #render(data) {
        const fields = shownFields(Object.keys(data));
        const key = JSON.stringify({ ...data, uptime: null });
        if (key === this.#renderedKey) {
            const uptime = data.uptime;
            if (typeof uptime === "number") {
                this.updateUptime(uptime);
            }
            return;
        }
        this.#renderedKey = key;

        if (this.#greeting) {
            this.#greeting.remove();
            this.#greeting = null;
        }
        this.#root.querySelectorAll(".column").forEach((el) => el.remove());
        this.#uptimeNode = null;

        const rows = this.#reserveRows(fields.length);
        const columns = Array.from({ length: COLUMN_COUNT }, () => {
            const column = document.createElement("div");
            column.className = "column";
            return column;
        });

        fields.forEach((field, index) => {
            const text = document.createElement("p");
            const label = document.createElement("span");
            label.className = "spec-key";
            label.textContent = field.replaceAll("_", " ");
            const valueNode = document.createTextNode(fieldText(data, field));
            text.append(label, valueNode);
            if (field === "uptime") {
                this.#uptimeNode = valueNode;
            }
            columns[Math.floor(index / rows)].appendChild(text);
        });

        this.#root.append(...columns);
    }

    /**
     * Sizes the plaque for `itemCount` fields through the custom properties
     * its stylesheet computes the height from.
     * @returns {number} rows per column
     */
    #reserveRows(itemCount) {
        const rows = Math.max(1, Math.ceil(itemCount / COLUMN_COUNT));
        this.#root.style.setProperty("--spec-rows", String(rows));
        this.#root.style.setProperty("--spec-items", String(itemCount));
        return rows;
    }
}
