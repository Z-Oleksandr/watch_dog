// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";

import { fakeCanvas } from "../../../test/fake_canvas.js";
import { createBatteryGauge, showBattery } from "./battery_dial.js";

const LIT_AC = { text: "AC", alert: false, isLit: true };

function shown(battery) {
    const gauge = {
        set: vi.fn(),
        setAuxReading: vi.fn(),
        setForcedAlert: vi.fn(),
        setUnit: vi.fn(),
    };
    showBattery(gauge, battery);
    return {
        value: gauge.set.mock.calls[0][0],
        unit: gauge.setUnit.mock.calls[0][0],
        power: gauge.setAuxReading.mock.calls[0][0],
        alert: gauge.setForcedAlert.mock.calls[0][0],
    };
}

const reading = (percent, external_power = false, charging = false) => ({
    percent,
    external_power,
    charging,
});

describe("createBatteryGauge", () => {
    it("shows_no_charge_before_the_first_reading", () => {
        const canvas = fakeCanvas();
        const gauge = createBatteryGauge(document.createElement("div"));
        gauge.step(Infinity);
        expect(canvas.texts.at(-1)).toBe("--");
        gauge.destroy();
    });
});

describe("showBattery", () => {
    it("shows_only_the_charge_on_battery_power", () => {
        expect(shown(reading(64))).toEqual({ value: 64, unit: "%", power: null, alert: false });
    });

    it("marks_external_power_and_charging", () => {
        expect(shown(reading(80, true))).toMatchObject({ power: LIT_AC, unit: "%" });
        expect(shown(reading(64, true, true))).toMatchObject({ power: LIT_AC, unit: "% +" });
    });

    it.each([
        [20, false, true],
        [20.4, false, true],
        [20.6, false, false],
        [5, true, false],
    ])("warns_at_%s_percent_with_external_power_%s_%s", (percent, powered, alert) => {
        expect(shown(reading(percent, powered)).alert).toBe(alert);
    });

    it("shows_neither_value_nor_warning_without_a_reading", () => {
        expect(shown(null)).toEqual({ value: null, unit: "%", power: null, alert: false });
    });
});
