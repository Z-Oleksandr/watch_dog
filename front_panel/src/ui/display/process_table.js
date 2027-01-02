import { PROCESS_ORDER } from "../../protocol/messages.js";
import { formatRunTime } from "../../util/format.js";

const MAX_ROWS = 40;
const UNKNOWN = "–";
const SHOWN_CLASS = "display_2--processes";

const ONE_DECIMAL = new Intl.NumberFormat("en-US", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
});
const WHOLE = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });

const orUnknown = (value, format) => (value === null ? UNKNOWN : format(value));

/**
 * `order` names the sort order of the frames that a column belongs to. A column
 * that `needsGpu` is only shown for an engine that reads the GPU of processes.
 */
const COLUMNS = Object.freeze([
    { key: "name", title: "Processes", text: (p) => p.name },
    {
        key: "cpu",
        title: "CPU %",
        hint: "100 % = one core",
        order: PROCESS_ORDER.CPU,
        text: (p) => orUnknown(p.cpu, (v) => ONE_DECIMAL.format(v)),
    },
    {
        key: "gpu",
        title: "GPU %",
        hint: "100 % = one GPU",
        order: PROCESS_ORDER.GPU,
        needsGpu: true,
        text: (p) => orUnknown(p.gpu ?? null, (v) => ONE_DECIMAL.format(v)),
    },
    {
        key: "ram",
        title: "RAM MB",
        order: PROCESS_ORDER.RAM,
        text: (p) => orUnknown(p.ram, (v) => WHOLE.format(v)),
    },
    { key: "run-time", title: "Running", text: (p) => orUnknown(p.run_time, formatRunTime) },
    { key: "pid", title: "PID", text: (p) => String(p.pid) },
]);

function createElement(tag, className = "") {
    const element = document.createElement(tag);
    element.className = className;
    return element;
}

/**
 * The live process list, shown in place of the teleprinter's rows. Those stay
 * in the page and go on working underneath, so earlier text and lines written
 * meanwhile are there again when the table closes.
 *
 * Rows are made once and a refresh only changes the cells that differ, so the
 * scroll position stays. Names come from any program on the host and are only
 * ever set as text.
 */
export class ProcessTable {
    #root;
    #scroller;
    #waiting;
    #status;
    #total;
    #unreadable;
    #headers;
    #rows;
    #order = null;
    #isShown = false;

    /**
     * @param {HTMLElement} root  The teleprinter.
     * @param {string} fontSize  The size of its text, as a CSS length.
     */
    constructor(root, fontSize) {
        this.#root = root;
        this.#headers = COLUMNS.map(({ key, title, hint = "" }) => {
            const header = createElement("th", `process-list__${key}`);
            header.scope = "col";
            header.title = hint;
            header.textContent = title;
            return header;
        });
        const title = createElement("span", "process-list__title");
        title.append(...this.#headers[0].childNodes);
        this.#total = createElement("span", "process-list__total");
        this.#unreadable = createElement("span", "process-list__unreadable");
        this.#headers[0].append(title, this.#total, this.#unreadable);
        this.#rows = Array.from({ length: MAX_ROWS }, () => this.#createRow());

        const table = createElement("table");
        const head = createElement("thead");
        const headRow = createElement("tr");
        const body = createElement("tbody");
        headRow.append(...this.#headers);
        head.append(headRow);
        body.append(...this.#rows.map(({ element }) => element));
        table.append(head, body);

        this.#waiting = createElement("p", "process-list__waiting");

        this.#scroller = createElement("div", "process-list");
        this.#scroller.style.setProperty("--teleprinter-font-size", fontSize);
        this.#scroller.tabIndex = 0;
        this.#scroller.hidden = true;
        this.#scroller.setAttribute("role", "region");
        this.#scroller.setAttribute("aria-label", "Process list");
        this.#scroller.setAttribute("aria-live", "off");
        this.#scroller.append(table, this.#waiting);

        this.#status = createElement("p", "process-list__status");
        this.#status.setAttribute("role", "status");
        root.prepend(this.#status, this.#scroller);
    }

    get isShown() {
        return this.#isShown;
    }

    /**
     * Opens the table without rows, until the first list arrives.
     * @param {string} order
     * @param {{ hasGpu?: boolean }} [options]  Whether to show what uses the GPU.
     */
    open(order, { hasGpu = false } = {}) {
        this.#isShown = true;
        this.#root.setAttribute("aria-live", "off");
        this.#root.classList.add(SHOWN_CLASS);
        this.#scroller.hidden = false;
        this.#waiting.hidden = false;
        this.#waiting.textContent = `Reading processes… ${
            order === PROCESS_ORDER.GPU ? "100 % GPU = one GPU" : "100 % CPU = one core"
        }`;
        this.#showGpuColumn(hasGpu);
        this.#showTotal("", 0);
        this.#rows.forEach(({ element }) => {
            element.hidden = true;
        });
        this.#markOrder(order);
    }

    /** @param {object} frame  A validated process list. */
    render({ order, total, unreadable, processes }) {
        if (order !== this.#order) {
            this.#markOrder(order);
        }
        this.#waiting.hidden = true;
        this.#showTotal(` (${WHOLE.format(total)})`, unreadable);
        this.#rows.forEach((row, i) => this.#renderRow(row, processes[i]));
    }

    scrollToTop() {
        this.#scroller.scrollTop = 0;
    }

    /**
     * Gives the teleprinter back. It becomes a live region again only after the
     * browser has laid out its rows, or its old text would be read out.
     */
    close() {
        const hadFocus = this.#scroller.contains(document.activeElement);
        this.#isShown = false;
        this.#scroller.hidden = true;
        this.#root.classList.remove(SHOWN_CLASS);
        if (hadFocus) {
            this.#root.tabIndex = -1;
            this.#root.focus({ preventScroll: true });
        }
        requestAnimationFrame(() =>
            requestAnimationFrame(() => {
                if (!this.#isShown) {
                    this.#root.setAttribute("aria-live", "polite");
                }
            })
        );
    }

    /** Tells screen readers about the list, whose refreshes stay silent. */
    announce(text) {
        this.#status.textContent = text;
    }

    #showGpuColumn(isShown) {
        this.#scroller.classList.toggle("process-list--gpu", isShown);
        COLUMNS.forEach(({ needsGpu = false }, i) => {
            const cells = [this.#headers[i], ...this.#rows.map((row) => row.cells[i])];
            cells.forEach((cell) => {
                cell.hidden = needsGpu && !isShown;
            });
        });
    }

    /** Says how many processes may be heavier than the ones at the top. */
    #showTotal(text, unreadable) {
        const isIncomplete = unreadable > 0;
        const count = WHOLE.format(unreadable);
        this.#total.textContent = text;
        this.#unreadable.textContent = isIncomplete ? ` ${count} hidden` : "";
        this.#headers[0].title = isIncomplete
            ? `The engine may not read ${count} processes, so they are not in this order`
            : "";
        this.#scroller.classList.toggle("process-list--incomplete", isIncomplete);
    }

    #createRow() {
        const element = createElement("tr");
        element.hidden = true;
        const cells = COLUMNS.map(({ key }, i) => {
            const cell = createElement(i === 0 ? "th" : "td", `process-list__${key}`);
            if (i === 0) {
                cell.scope = "row";
            }
            return cell;
        });
        element.append(...cells);
        return { element, cells, texts: cells.map(() => "") };
    }

    #renderRow({ element, cells, texts }, process) {
        element.hidden = process === undefined;
        if (process === undefined) {
            return;
        }
        COLUMNS.forEach(({ text }, i) => {
            const next = text(process);
            if (next !== texts[i]) {
                texts[i] = next;
                cells[i].textContent = next;
            }
        });
        if (cells[0].title !== process.name) {
            cells[0].title = process.name;
        }
    }

    #markOrder(order) {
        this.#order = order;
        COLUMNS.forEach((column, i) => {
            if (column.order === undefined) {
                return;
            }
            if (column.order === order) {
                this.#headers[i].setAttribute("aria-sort", "descending");
            } else {
                this.#headers[i].removeAttribute("aria-sort");
            }
        });
        this.#scroller.dataset.order = order;
        this.scrollToTop();
    }
}
