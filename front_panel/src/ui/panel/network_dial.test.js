// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeCanvas } from "../../../test/fake_canvas.js";
import { NETWORK } from "../../demo/config.js";
import { NetworkGauge, formatRate } from "./network_dial.js";

const KB_PER_MBIT = 125;
const COOLDOWN_S = 30;

describe("formatRate", () => {
    it.each([
        [0, "0.0"],
        [0.04, "0.0"],
        [0.05, "0.1"],
        [9.94, "9.9"],
        [9.95, "10"],
        [94.6, "95"],
        [1000, "1000"],
    ])("words_%s_mbit_as_%s", (mbit, text) => {
        expect(formatRate(mbit)).toBe(text);
    });
});

describe("network gauge", () => {
    let root;
    let gauge;

    beforeEach(() => {
        vi.useFakeTimers({ toFake: ["performance"] });
        fakeCanvas();
        root = document.createElement("div");
        gauge = new NetworkGauge(root, "Down");
    });

    afterEach(() => {
        gauge.destroy();
        vi.useRealTimers();
    });

    const announced = () => root.getAttribute("aria-valuenow");

    /** One reading a second, as the engine sends them; returns the range after each. */
    function receive(mbit, seconds = 1, dial = gauge) {
        return Array.from({ length: seconds }, () => {
            vi.advanceTimersByTime(1000);
            dial.showTraffic(mbit * KB_PER_MBIT);
            return dial.maxValue;
        });
    }

    it("converts_kilobytes_to_megabits", () => {
        gauge.showTraffic(1000);
        expect(announced()).toBe("8.0");
    });

    it("divides_by_the_time_the_traffic_was_counted_over", () => {
        gauge.showTraffic(1000, { intervalMs: 1600 });
        expect(announced()).toBe("5.0");
    });

    it("starts_on_the_smallest_range", () => {
        expect(gauge.maxValue).toBe(10);
    });

    it.each([
        [0.2, 10],
        [11, 10],
        [11.1, 100],
        [110, 100],
        [111, 1000],
        [300, 1000],
        [1100, 1000],
    ])("fits_%s_mbit_at_once_on_the_range_to_%s", (mbit, range) => {
        expect(receive(mbit)).toEqual([range]);
    });

    it("needs_two_rates_in_a_row_for_the_largest_range", () => {
        expect(receive(2500, 2)).toEqual([1000, 10_000]);
    });

    it("keeps_a_gigabit_line_on_its_range_when_it_reads_slightly_over", () => {
        expect(receive(1100, 3).at(-1)).toBe(1000);
    });

    it("keeps_a_gigabit_line_on_its_range_when_single_frames_read_too_high", () => {
        const ranges = [1200, 900, 1200, 900].flatMap((mbit) => receive(mbit));
        expect(new Set(ranges)).toEqual(new Set([1000]));
    });

    it("keeps_the_largest_range_beyond_its_end", () => {
        expect(receive(12_500, 3).at(-1)).toBe(10_000);
        expect(announced()).toBe("10000");
        expect(root.getAttribute("aria-valuetext")).toBe("12500 Mb/s");
    });

    it.each([9.4, 94, 97, 940])("keeps_a_steady_line_at_%s_mbit_on_its_range", (mbit) => {
        const gaps = [1000, 1070, 1520, 480, 1000, 930, 1130, 870];
        const ranges = Array.from({ length: 10 }, () => gaps)
            .flat()
            .map((intervalMs) => {
                vi.advanceTimersByTime(intervalMs);
                const kilobytes = Math.round((mbit * KB_PER_MBIT * intervalMs) / 1000);
                gauge.showTraffic(kilobytes, { intervalMs });
                return gauge.maxValue;
            });
        const own = [10, 100, 1000].find((range) => mbit < range);
        expect(new Set(ranges)).toEqual(new Set([own]));
    });

    it("stays_within_a_gigabit_for_the_largest_burst_of_the_demo", () => {
        gauge.showTraffic(NETWORK.burstDownKb.max);
        gauge.showTraffic(NETWORK.burstDownKb.max);
        expect(gauge.maxValue).toBe(1000);
    });

    describe("after high traffic", () => {
        it("returns_after_30_seconds_straight_to_the_range_that_fits", () => {
            receive(300);
            const ranges = receive(0.2, COOLDOWN_S);
            expect(ranges.at(-2)).toBe(1000);
            expect(ranges.at(-1)).toBe(10);
        });

        it("returns_to_the_range_of_the_highest_rate_of_that_time", () => {
            receive(300);
            receive(1, 19);
            receive(50);
            expect(receive(1, 10).at(-1)).toBe(100);
            const ranges = receive(1, 20);
            expect([ranges.at(-2), ranges.at(-1)]).toEqual([100, 10]);
        });

        it("returns_from_the_largest_range", () => {
            receive(2500, 2);
            expect(receive(1000, COOLDOWN_S).at(-1)).toBe(1000);
        });

        it("waits_again_after_a_single_higher_rate", () => {
            receive(300);
            receive(1, COOLDOWN_S - 1);
            receive(101);
            expect(receive(1, COOLDOWN_S - 1).at(-1)).toBe(1000);
            expect(receive(1)).toEqual([10]);
        });

        it("changes_at_most_twice_in_30_seconds_around_a_border", () => {
            const rates = [90, 112, 99, 108, 95, 115];
            const ranges = Array.from({ length: 20 }, () => rates)
                .flat()
                .flatMap((mbit) => receive(mbit));
            const changes = ranges.filter((range, i) => i > 0 && range !== ranges[i - 1]);
            expect(changes).toEqual([1000]);
        });

        it("counts_time_and_not_readings", () => {
            receive(300);
            const ranges = Array.from({ length: 10 }, () => {
                vi.advanceTimersByTime(3000);
                gauge.showTraffic(5);
                return gauge.maxValue;
            });
            expect([ranges.at(-2), ranges.at(-1)]).toEqual([1000, 10]);
        });

        it("does_not_count_a_pause_in_the_readings", () => {
            receive(300);
            receive(1, 10);
            vi.advanceTimersByTime(6000);
            gauge.showTraffic(1);
            expect(gauge.maxValue).toBe(1000);
            expect(receive(1, COOLDOWN_S - 1).at(-1)).toBe(1000);
            expect(receive(1)).toEqual([10]);
        });

        it("widens_again_after_returning", () => {
            receive(300);
            receive(1, COOLDOWN_S);
            expect(receive(300)).toEqual([1000]);
        });

        it("leaves_the_other_dial_alone", () => {
            const other = new NetworkGauge(document.createElement("div"), "Up");
            receive(300);
            expect([gauge.maxValue, other.maxValue]).toEqual([1000, 10]);
            other.destroy();
        });

        it("starts_afresh_when_reset", () => {
            receive(2500, 2);
            gauge.reset();
            expect(gauge.maxValue).toBe(10);
            expect(announced()).toBe("0.0");
            expect(receive(2500)).toEqual([1000]);
        });
    });

    describe("during the gauge test", () => {
        const test = (mbit) => {
            vi.advanceTimersByTime(1000);
            gauge.showTraffic(mbit * KB_PER_MBIT, { isTesting: true });
        };

        it.each([0.2, 50, 2500])("shows_950_on_the_gigabit_range_at_%s_mbit", (mbit) => {
            test(mbit);
            test(mbit);
            expect(gauge.maxValue).toBe(1000);
            expect(announced()).toBe("950");
        });

        it("returns_at_once_to_the_range_of_the_traffic", () => {
            receive(50);
            test(50);
            expect(receive(50)).toEqual([100]);
        });

        it("follows_the_traffic_meanwhile", () => {
            receive(300);
            for (let second = 0; second < COOLDOWN_S; second++) {
                test(1);
            }
            expect(receive(1)).toEqual([10]);
        });
    });

    it.each([
        [1, ["0", "2.5", "5", "7.5", "10"]],
        [50, ["0", "25", "50", "75", "100"]],
        [500, ["0", "250", "500", "750", "1000"]],
        [2500, ["0", "2.5k", "5k", "7.5k", "10k"]],
    ])("words_the_numerals_of_the_range_for_%s_mbit", (mbit, numerals) => {
        receive(mbit, 2);
        const { max, majorTicks, formatTick } = gauge.opts;
        const marks = Array.from({ length: majorTicks }, (_, i) => (max * i) / (majorTicks - 1));
        expect(marks.map(formatTick)).toEqual(numerals);
    });
});
