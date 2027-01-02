import { vi } from "vitest";

import { createRequest } from "../src/features/context.js";
import { installMenu } from "../src/features/menu.js";
import { Button } from "../src/render/controls/button.js";
import { ToggleSwitch } from "../src/render/controls/toggle_switch.js";
import { createStores } from "../src/state/stores.js";
import { StreamRegistry } from "../src/state/streams.js";
import { STATE } from "../src/transport/socket.js";
import { Display } from "../src/ui/display/display.js";
import { ProcessTable } from "../src/ui/display/process_table.js";

const ROWS = 30;
const ROW_PX = 20;

class FakeLabel {
    text = null;

    setText(text) {
        this.text = text;
    }
}

/** A transport that records what is sent while its `state` is open. */
class FakeTransport extends EventTarget {
    state = STATE.OPEN;
    sent = [];

    send(type, message) {
        if (this.state !== STATE.OPEN) {
            return false;
        }
        this.sent.push([type, message]);
        return true;
    }

    changeState(state) {
        this.state = state;
        this.dispatchEvent(new CustomEvent("statechange", { detail: { state } }));
    }
}

function createControls() {
    const create = (Control) =>
        [0, 1, 2].map((number) => new Control(number, null, null, null, new FakeLabel()));
    const buttons = create(Button);
    return {
        buttons,
        toggles: create(ToggleSwitch),
        resetButtons: () => buttons.forEach((button) => button.resetToDefault()),
    };
}

/**
 * The panel without its 3D scene: real buttons, switches, menu and teleprinter
 * in front of a transport that only records.
 */
export function createFakePanel() {
    const root = document.createElement("section");
    document.body.replaceChildren(root);
    const display = new Display(root, { reducedMotion: true });
    root.querySelector(".display2Rows").style.lineHeight = `${ROW_PX}px`;
    display.resize(ROWS * ROW_PX);
    const transport = new FakeTransport();
    const ctx = {
        transport,
        display,
        processTable: new ProcessTable(root),
        stores: createStores(),
        streams: new StreamRegistry(),
        portals: { show: vi.fn() },
        controls: createControls(),
        panel: { setNetTesting: vi.fn(), zero: vi.fn() },
        request: createRequest(transport),
    };
    installMenu(ctx);
    const [functions, extButtons] = ctx.controls.toggles;
    return {
        ctx,
        root,
        functions,
        extButtons,
        labels: () => ctx.controls.buttons.map((button) => button.label.text),
        lines: () =>
            [...root.querySelectorAll(".display2Row")]
                .map((row) => row.textContent)
                .filter((text) => text !== ""),
        press: (label) => {
            const button = ctx.controls.buttons.find(({ label: { text } }) => text === label);
            if (!button) {
                throw new Error(`no button is labelled "${label}"`);
            }
            button.press();
        },
    };
}
