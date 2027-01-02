import { Activity } from "./activity.js";
import { spawnChart, showLatestChart } from "./chart_picker.js";
import { startContainerStdout } from "./docker_stream.js";
import { startLogger } from "./logging.js";
import { showProcessList } from "./process_list.js";
import { resetConnection } from "./reconnect.js";
import { STATE } from "../transport/socket.js";

/** Pause before a sub-menu starts, so the display finishes its line first. */
const FEATURE_START_DELAY_MS = 1000;

/**
 * Wires the default meaning of every button and toggle, and the sub-menus
 * the "functions" and "ext buttons" toggles expose.
 * @param {import("./context.js").PanelContext} ctx
 */
export function installMenu(ctx) {
    const { display, controls, panel, transport } = ctx;
    const [button0, button1, button2] = controls.buttons;
    const [functionsToggle, extButtonsToggle, netTestToggle] = controls.toggles;

    const activity = new Activity();

    button0.setDefault(() => spawnChart(ctx, activity.begin()), "get chart");
    button1.setDefault(() => display.clear(), "clear D2");
    button2.setDefault(() => resetConnection(ctx), "reset WS");

    function leaveFunction() {
        activity.end();
        if (display.isPending) {
            display.pendingChoice("Canceled", true);
        }
    }

    /** @param {(signal: AbortSignal) => void} start */
    function startAfter(line, start) {
        const signal = activity.begin();
        display.writeLine(line);
        setTimeout(() => {
            if (!signal.aborted) {
                start(signal);
            }
        }, FEATURE_START_DELAY_MS);
    }

    function startProcessList() {
        if (transport.state !== STATE.OPEN) {
            display.writeLine("No process list: no connection to engine");
            return;
        }
        showProcessList(ctx, activity.begin(), () => {
            activity.end();
            assignFunctionButtons();
        });
    }

    function enableExtraFunctions() {
        display.writeLine("Enable extra functions");
        assignFunctionButtons();
    }

    function assignFunctionButtons() {
        button0.assign(
            () => startAfter("Start logging setup", () => startLogger(ctx, enableExtraFunctions)),
            "logging"
        );
        button1.assign(
            () =>
                startAfter("Start container stdout", (signal) =>
                    startContainerStdout(ctx, signal, enableExtraFunctions)
                ),
            "docker log"
        );
        button2.assign(startProcessList, "processes");
    }

    function assignExtButtons() {
        button0.assign(() => showLatestChart(ctx, activity.begin()), "latest log");
        button1.assign(() => display.scrollUp(), "scroll up");
        button2.assign(() => display.scrollDown(), "scroll down");
    }

    /**
     * Ends the running function and gives the buttons the meaning that the
     * switches ask for now, however quickly they were flipped.
     */
    function followSwitches() {
        leaveFunction();
        if (extButtonsToggle.state) {
            assignExtButtons();
        } else if (functionsToggle.state) {
            assignFunctionButtons();
        } else {
            controls.resetButtons();
        }
    }

    /**
     * Leaves the buttons alone when the other menu has already taken them over,
     * since assigning them again would drop a press that has just begun.
     */
    function followUnlessReplacedBy(otherToggle) {
        if (!otherToggle.state) {
            followSwitches();
        }
    }

    /** The two menus exclude each other. */
    function switchOff(toggle) {
        if (toggle.state) {
            toggle.toggle();
        }
    }

    functionsToggle.setDefault(
        () => {
            switchOff(extButtonsToggle);
            followSwitches();
            display.writeLine("Enable extra functions");
        },
        () => {
            followUnlessReplacedBy(extButtonsToggle);
            display.writeLine("Disable extra functions");
        },
        "functions"
    );

    extButtonsToggle.setDefault(
        () => {
            switchOff(functionsToggle);
            followSwitches();
        },
        () => followUnlessReplacedBy(functionsToggle),
        "ext buttons"
    );

    netTestToggle.setDefault(
        () => {
            display.writeLine("Testing net gauges");
            panel.setNetTesting(true);
        },
        () => {
            display.writeLine("Finished testing net gauges");
            panel.setNetTesting(false);
        },
        "net_g test"
    );
}
