// @vitest-environment jsdom
import { AnimationClip, Group, NumberKeyframeTrack, OrthographicCamera, Scene } from "three";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ControlPanel } from "./controls.js";

const SETTLE_MS = 2000;

const { render } = vi.hoisted(() => ({ render: vi.fn() }));

vi.mock("./scene.js", () => ({
    createScene: () => ({
        scene: new Scene(),
        camera: new OrthographicCamera(),
        renderer: { render, setSize() {} },
        dispose() {},
    }),
    loadGltf: async () => ({
        scene: new Group(),
        animations: [
            new AnimationClip("press", 0.5, [
                new NumberKeyframeTrack(".position[x]", [0, 0.5], [0, 1]),
            ]),
        ],
    }),
    disposeObject() {},
}));

function fakeCanvasContext() {
    return new Proxy({}, { get: () => () => ({}), set: () => true });
}

describe("ControlPanel", () => {
    let panel;
    let fontsLoaded;

    beforeEach(async () => {
        vi.useFakeTimers({
            toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance", "setTimeout"],
        });
        vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(fakeCanvasContext);
        const ready = new Promise((resolve) => {
            fontsLoaded = resolve;
        });
        Object.defineProperty(document, "fonts", { value: { ready }, configurable: true });

        panel = new ControlPanel(document.createElement("div"), document.createElement("canvas"));
        await panel.ready;
        vi.advanceTimersByTime(SETTLE_MS);
        render.mockClear();
    });

    afterEach(() => {
        panel.destroy();
        delete document.fonts;
        vi.useRealTimers();
    });

    it("renders_nothing_while_idle", () => {
        vi.advanceTimersByTime(SETTLE_MS);
        expect(render).not.toHaveBeenCalled();
    });

    it("renders_a_new_button_label_while_idle", () => {
        panel.buttons[0].assign(() => {}, "+");
        vi.advanceTimersByTime(SETTLE_MS);
        expect(render).toHaveBeenCalled();
    });

    it("renders_a_new_toggle_label_while_idle", () => {
        const noop = () => {};
        panel.toggles[0].assign(noop, noop, "functions");
        vi.advanceTimersByTime(SETTLE_MS);
        expect(render).toHaveBeenCalled();
    });

    it("renders_labels_again_once_the_fonts_are_ready", async () => {
        fontsLoaded();
        await document.fonts.ready;
        vi.advanceTimersByTime(SETTLE_MS);
        expect(render).toHaveBeenCalled();
    });

    it("renders_a_toggle_flipped_without_a_click", () => {
        panel.toggles[0].toggle();
        vi.advanceTimersByTime(SETTLE_MS);
        expect(render).toHaveBeenCalled();
    });

    it("renders_a_button_pressed_without_a_click", () => {
        panel.buttons[0].press();
        vi.advanceTimersByTime(SETTLE_MS);
        expect(render).toHaveBeenCalled();
    });

    it("stops_rendering_once_an_animation_has_settled", () => {
        panel.toggles[0].toggle();
        vi.advanceTimersByTime(SETTLE_MS);
        render.mockClear();
        vi.advanceTimersByTime(SETTLE_MS);
        expect(render).not.toHaveBeenCalled();
    });
});
