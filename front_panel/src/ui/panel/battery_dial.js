import { DecoGauge } from "../../render/gauge/deco_gauge.js";
import { getTheme } from "../../util/theme.js";

/** Charge in percent at which the readout turns ruby, unless the charger is connected. */
const LOW_PERCENT = 20;
const FAIR_PERCENT = 40;

const UNIT = "%";
/** The plus stands in the readout because the needle never passes there. */
const CHARGING_UNIT = "% +";

/** @param {HTMLElement} root */
export function createBatteryGauge(root) {
    const theme = getTheme();
    const gauge = new DecoGauge(root, {
        label: "Battery",
        unit: UNIT,
        max: 100,
        zones: [
            { from: 0, to: LOW_PERCENT, color: theme.ruby },
            { from: LOW_PERCENT, to: FAIR_PERCENT, color: theme.amber },
            { from: FAIR_PERCENT, to: 100, color: theme.emerald },
        ],
    });
    gauge.set(null);
    return gauge;
}

/**
 * Shows the battery of a stats frame, or that there is no reading. A lit `AC`
 * above the hub means mains power, a plus after the charge that it is rising.
 * @param {DecoGauge} gauge
 * @param {{ percent: number, external_power: boolean, charging: boolean } | null} battery
 */
export function showBattery(gauge, battery) {
    const isPowered = battery !== null && battery.external_power;
    const isLow = battery !== null && Math.round(battery.percent) <= LOW_PERCENT;
    gauge.setForcedAlert(isLow && !isPowered);
    gauge.setAuxReading(isPowered ? { text: "AC", alert: false, isLit: true } : null);
    gauge.setUnit(battery?.charging ? CHARGING_UNIT : UNIT);
    gauge.set(battery === null ? null : battery.percent);
}
