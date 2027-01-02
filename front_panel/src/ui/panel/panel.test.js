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
    storage: "storage-cluster",
    ram: "ram-gauge",
    netDown: "net-down-gauge",
    netUp: "net-up-gauge",
});

describe("Panel", () => {
    let panel;

    beforeEach(() => {
        localStorage.clear();
        fakeCanvas();
        document.body.innerHTML = "";
        const roots = {};
        for (const [name, id] of Object.entries(ROOT_IDS)) {
            roots[name] = document.createElement("div");
            roots[name].id = id;
            document.body.append(roots[name]);
        }
        panel = new Panel(roots);
    });

    const announced = (id) => document.getElementById(id).getAttribute("aria-valuenow");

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
