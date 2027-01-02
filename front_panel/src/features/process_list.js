import { PROCESS_ORDER, PROCESS_ORDER_MESSAGE, REQUEST_TYPE } from "../protocol/messages.js";
import { PRESS_DELAY_MS } from "../render/controls/button.js";
import { STATE } from "../transport/socket.js";

/** The engine may need 5.5 s for its first list when a read fails. */
export const FIRST_LIST_TIMEOUT_MS = 8000;
/** Three lists missed. One failed read delays the next list by about 8 s. */
export const NEXT_LIST_TIMEOUT_MS = 10_000;

/** Presses this soon after a button changed its order are the end of a double click. */
export const IGNORED_AFTER_CHANGE_MS = 500;

/** The sort orders on a machine with a GPU, as their columns stand in the table. */
const ORDERS_WITH_GPU = Object.freeze([PROCESS_ORDER.CPU, PROCESS_ORDER.GPU, PROCESS_ORDER.RAM]);

const ORDER_NAMES = Object.freeze({
    [PROCESS_ORDER.CPU]: "CPU",
    [PROCESS_ORDER.GPU]: "GPU",
    [PROCESS_ORDER.RAM]: "RAM",
});

/**
 * Lets one button offer changing sort orders. It is only assigned when its order
 * changes, since that drops a press that has just begun.
 * @param {import("../render/controls/button.js").Button} button
 * @param {(order: string) => void} sortBy
 * @returns {(order: string) => void}  Makes the button offer an order.
 */
function createSortButton(button, sortBy) {
    let offered = null;
    let changedAt = -Infinity;

    return (order) => {
        if (order === offered) {
            return;
        }
        if (offered !== null) {
            changedAt = performance.now();
        }
        offered = order;
        button.assign(() => {
            const pressedAt = performance.now() - PRESS_DELAY_MS;
            if (pressedAt - changedAt >= IGNORED_AFTER_CHANGE_MS) {
                sortBy(order);
            }
        }, `sort by ${ORDER_NAMES[order]}`);
    };
}

/**
 * "processes": a live list of the heaviest processes on the teleprinter.
 *
 * With a GPU there are three sort orders, and the two buttons for them offer the
 * ones not in use.
 *
 * Runs until `signal` is aborted, which is the only way it ends: the operator,
 * a lost connection and a silent engine all go through `leave`.
 *
 * @param {import("./context.js").PanelContext} ctx
 * @param {AbortSignal} signal
 * @param {() => void} leave  Aborts `signal` and brings the functions back.
 */
export function showProcessList(ctx, signal, leave) {
    const { display, controls, transport, stores, processTable } = ctx;
    const hasGpu = Boolean(stores.topology.get()?.has_process_gpu);
    let order = PROCESS_ORDER.CPU;
    let hasList = false;
    let timer = null;

    function leaveAfter(timeoutMs, reason) {
        clearTimeout(timer);
        timer = setTimeout(() => {
            leave();
            processTable.announce(reason);
            display.writeLine(reason);
        }, timeoutMs);
    }

    function request(next) {
        order = next;
        processTable.announce(`Process list, sorted by ${ORDER_NAMES[order]}`);
        transport.send(REQUEST_TYPE.START_PROCESS_LIST, PROCESS_ORDER_MESSAGE[order]);
    }

    function sortBy(next) {
        if (next === order) {
            processTable.scrollToTop();
            return;
        }
        if (!hasList) {
            processTable.open(next, { hasGpu });
        }
        request(next);
        if (hasGpu) {
            offerOtherOrders();
        }
    }

    const sortButtons = controls.buttons
        .slice(0, 2)
        .map((button) => createSortButton(button, sortBy));

    function offerOtherOrders() {
        const others = ORDERS_WITH_GPU.filter((other) => other !== order);
        sortButtons.forEach((offer, i) => offer(others[i]));
    }

    const unsubscribe = stores.processList.subscribe((frame) => {
        if (frame.order !== order) {
            return;
        }
        hasList = true;
        processTable.render(frame);
        leaveAfter(NEXT_LIST_TIMEOUT_MS, "The process list stopped arriving.");
    });

    transport.addEventListener(
        "statechange",
        ({ detail: { state } }) => {
            if (state !== STATE.OPEN) {
                leave();
                processTable.announce("Process list closed: no connection to engine");
            }
        },
        { signal }
    );

    signal.addEventListener(
        "abort",
        () => {
            clearTimeout(timer);
            unsubscribe();
            if (transport.state === STATE.OPEN) {
                transport.send(REQUEST_TYPE.STOP_PROCESS_LIST, 0);
            }
            processTable.close();
            processTable.announce("Process list closed");
        },
        { once: true }
    );

    if (hasGpu) {
        offerOtherOrders();
    } else {
        controls.buttons[0].assign(() => sortBy(PROCESS_ORDER.CPU), "by CPU");
        controls.buttons[1].assign(() => sortBy(PROCESS_ORDER.RAM), "by RAM");
    }
    controls.buttons[2].assign(leave, "stop list");

    processTable.open(order, { hasGpu });
    leaveAfter(
        FIRST_LIST_TIMEOUT_MS,
        "No process list from the engine. It may be an older version."
    );
    request(order);
}
