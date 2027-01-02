import { PROCESS_ORDER, PROCESS_ORDER_MESSAGE, REQUEST_TYPE } from "../protocol/messages.js";
import { STATE } from "../transport/socket.js";

/** The engine may need 5.5 s for its first list when a read fails. */
export const FIRST_LIST_TIMEOUT_MS = 8000;
/** Three lists missed. One failed read delays the next list by about 8 s. */
export const NEXT_LIST_TIMEOUT_MS = 10_000;

const ORDER_NAMES = Object.freeze({
    [PROCESS_ORDER.CPU]: "CPU",
    [PROCESS_ORDER.RAM]: "RAM",
});

/**
 * "processes": a live list of the heaviest processes on the teleprinter.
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
            processTable.open(next);
        }
        request(next);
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

    controls.buttons[0].assign(() => sortBy(PROCESS_ORDER.CPU), "by CPU");
    controls.buttons[1].assign(() => sortBy(PROCESS_ORDER.RAM), "by RAM");
    controls.buttons[2].assign(leave, "stop list");

    processTable.open(order);
    leaveAfter(
        FIRST_LIST_TIMEOUT_MS,
        "No process list from the engine. It may be an older version."
    );
    request(order);
}
