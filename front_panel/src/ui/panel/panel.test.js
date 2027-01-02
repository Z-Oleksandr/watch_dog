// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { fakeCanvas } from "../../../test/fake_canvas.js";
import { Panel } from "./panel.js";

const TOPOLOGY = Object.freeze({
    data_type: 0,
    num_cpus: 8,
    num_disks: 2,
    disks_space: [500, 1000],
    init_ram_total: 16000,
    temp_sensors: [
        { label: "cpu", critical: 100 },
        { label: "ssd", critical: 80 },
    ],
});

const STATS = Object.freeze({
    data_type: 1,
    cpu_usage: [1, 2, 3, 4, 5, 6, 7, 8],
    ram_used: 4000,
    disks_used_space: [100_000, 200_000],
    network_received: 12,
    network_transmitted: 8,
    uptime: 4242,
    temperatures: [50, 41],
});

const ROOT_IDS = Object.freeze({
    cpu: "cpu-cluster",
    temp: "temp-cluster",
    gpu: "gpu-cluster",
    storage: "storage-cluster",
    ram: "ram-gauge",
    netDown: "net-down-gauge",
    netUp: "net-up-gauge",
    battery: "battery-gauge",
});

describe("Panel", () => {
    let panel;
    let roots;

    beforeEach(() => {
        localStorage.clear();
        fakeCanvas();
        document.body.innerHTML = "";
        roots = {};
        for (const [name, id] of Object.entries(ROOT_IDS)) {
            roots[name] = document.createElement("div");
            roots[name].id = id;
            document.body.append(roots[name]);
        }
        roots.battery.hidden = true;
        roots.gpu.hidden = true;
        panel = new Panel(roots);
    });

    const announced = (id) => document.getElementById(id).getAttribute("aria-valuenow");
    const batterySlot = () => document.getElementById("battery-gauge");

    afterEach(() => panel.destroy());

    const stackedClusters = () =>
        [...document.querySelectorAll(".deco-cluster--stacked")].map((el) => el.parentElement.id);

    const downEnd = () => document.getElementById("net-down-gauge").getAttribute("aria-valuemax");

    it("stacks_only_the_disk_gauges", () => {
        panel.applyTopology(TOPOLOGY);
        expect(stackedClusters()).toEqual(["storage-cluster"]);
    });

    it("shows_received_and_transmitted_rates_on_their_own_dials", () => {
        panel.applyTopology(TOPOLOGY);
        panel.applyStats({ ...STATS, network_received: 1000, network_transmitted: 250 });
        expect([announced("net-down-gauge"), announced("net-up-gauge")]).toEqual(["8.0", "2.0"]);
    });

    it("shows_the_test_rate_on_both_network_dials_while_testing", () => {
        panel.applyTopology(TOPOLOGY);
        panel.setNetTesting(true);
        panel.applyStats(STATS);
        expect([announced("net-down-gauge"), announced("net-up-gauge")]).toEqual(["950", "950"]);
    });

    it("shows_no_battery_unless_the_engine_reports_one", () => {
        panel.applyTopology(TOPOLOGY);
        expect(batterySlot().hidden).toBe(true);
    });

    it("shows_the_battery_when_a_restarted_engine_reports_one", () => {
        panel.applyTopology(TOPOLOGY);
        panel.applyTopology({ ...TOPOLOGY, has_battery: true });
        expect(batterySlot().hidden).toBe(false);
    });

    it("removes_the_battery_when_a_restarted_engine_reports_none", () => {
        panel.applyTopology({ ...TOPOLOGY, has_battery: true });
        panel.applyTopology(TOPOLOGY);
        expect(batterySlot().hidden).toBe(true);
        expect(batterySlot().childElementCount).toBe(0);
    });

    it("remembers_the_battery_for_the_next_visit", () => {
        panel.applyTopology({ ...TOPOLOGY, has_battery: true });
        panel.destroy();
        batterySlot().hidden = true;
        panel = new Panel(roots);
        expect(batterySlot().hidden).toBe(false);
    });

    it("shows_the_charge_and_drops_it_when_the_connection_is_lost", () => {
        panel.applyTopology({ ...TOPOLOGY, has_battery: true });
        panel.applyStats({
            ...STATS,
            battery: { percent: 64.4, external_power: false, charging: false },
        });
        const shown = announced("battery-gauge");
        panel.zero();
        expect([shown, announced("battery-gauge")]).toEqual(["64", null]);
    });

    it("keeps_the_place_of_the_temperature_on_the_next_visit_only_with_sensors", () => {
        const hasDial = () => document.querySelector("#temp-cluster .cluster-summary") !== null;
        const shown = [[], [{ label: "nvme", critical: null }]].map((temp_sensors) => {
            panel.applyTopology({ ...TOPOLOGY, temp_sensors });
            panel.destroy();
            panel = new Panel(roots);
            return hasDial();
        });
        expect(shown).toEqual([false, true]);
    });

    describe("GPU section", () => {
        const ONE_GPU = Object.freeze({ ...TOPOLOGY, gpus: [{ name: "Apple M1 Max" }] });
        const THREE_GPUS = Object.freeze({
            ...TOPOLOGY,
            gpus: [{ name: "A" }, { name: "B" }, { name: null }],
        });
        const gpuSlot = () => document.getElementById("gpu-cluster");
        const summary = () =>
            gpuSlot().querySelector(".cluster-summary").getAttribute("aria-valuenow");
        const members = () =>
            [...gpuSlot().querySelectorAll(".cluster-member")].map((dial) => [
                dial.getAttribute("aria-label"),
                dial.getAttribute("aria-valuenow"),
            ]);

        it("is_absent_unless_the_engine_reports_a_gpu", () => {
            panel.applyTopology(TOPOLOGY);
            panel.applyStats(STATS);
            expect([gpuSlot().hidden, gpuSlot().childElementCount]).toEqual([true, 0]);
        });

        it("shows_a_single_gpu_on_one_dial", () => {
            panel.applyTopology(ONE_GPU);
            panel.applyStats({ ...STATS, gpu_usage: [41.7] });
            expect([gpuSlot().hidden, summary(), members()]).toEqual([false, "42", []]);
        });

        it("shows_the_busiest_of_several_gpus_and_each_of_them", () => {
            panel.applyTopology(THREE_GPUS);
            panel.applyStats({ ...STATS, gpu_usage: [3, null, 88] });
            expect(summary()).toBe("88");
            expect(members()).toEqual([
                ["A", "3"],
                ["B", null],
                ["GPU 2", "88"],
            ]);
        });

        it.each([
            ["null", { gpu_usage: [null] }, ONE_GPU],
            ["null_for_all", { gpu_usage: [null, null, null] }, THREE_GPUS],
            ["no_field", {}, ONE_GPU],
        ])("has_no_reading_after_%s", (_, usage, topology) => {
            panel.applyTopology(topology);
            panel.applyStats({ ...STATS, ...usage });
            expect(summary()).toBeNull();
        });

        it("is_remembered_for_the_next_visit", () => {
            panel.applyTopology(ONE_GPU);
            panel.destroy();
            gpuSlot().hidden = true;
            panel = new Panel(roots);
            expect([gpuSlot().hidden, gpuSlot().childElementCount]).toEqual([false, 1]);
        });

        it("goes_away_when_a_restarted_engine_reports_no_gpu", () => {
            panel.applyTopology(ONE_GPU);
            panel.applyTopology(TOPOLOGY);
            expect([gpuSlot().hidden, gpuSlot().childElementCount]).toEqual([true, 0]);
            panel.destroy();
            panel = new Panel(roots);
            expect(gpuSlot().hidden).toBe(true);
        });
    });

    it("divides_the_traffic_by_the_time_it_was_counted_over", () => {
        panel.applyTopology(TOPOLOGY);
        panel.applyStats({ ...STATS, network_received: 1000, network_interval_ms: 1600 });
        expect(announced("net-down-gauge")).toBe("5.0");
    });

    it("returns_to_the_range_of_the_traffic_after_the_network_test", () => {
        panel.applyTopology(TOPOLOGY);
        panel.setNetTesting(true);
        panel.applyStats(STATS);
        const whileTesting = downEnd();
        panel.setNetTesting(false);
        panel.applyStats(STATS);
        expect([whileTesting, downEnd()]).toEqual(["1000", "10"]);
    });

    it("starts_afresh_on_the_smallest_network_range_after_a_lost_connection", () => {
        panel.applyTopology(TOPOLOGY);
        panel.applyStats({ ...STATS, network_received: 30_000 });
        const widened = downEnd();
        panel.zero();
        expect([widened, downEnd()]).toEqual(["1000", "10"]);
    });

    it("never_shows_more_than_a_full_storage_total", () => {
        panel.applyTopology({ ...TOPOLOGY, num_disks: 2, disks_space: [20, 1] });
        panel.applyStats({ ...STATS, disks_used_space: [20_900, 1900] });
        const total = document.querySelector("#storage-cluster .cluster-summary");
        expect(total.getAttribute("aria-valuenow")).toBe("100");
        expect(total.hasAttribute("aria-valuetext")).toBe(false);
    });

    it("shows_no_members_for_a_single_disk", () => {
        panel.applyTopology({ ...TOPOLOGY, num_disks: 1, disks_space: [500] });
        expect(document.querySelectorAll("#storage-cluster .cluster-member")).toHaveLength(0);
    });
});
