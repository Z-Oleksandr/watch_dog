// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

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

const ROOT_IDS = Object.freeze({
    cpu: "cpu-cluster",
    temp: "temp-cluster",
    storage: "storage-cluster",
    ram: "ram-gauge",
    netDown: "net-down-gauge",
    netUp: "net-up-gauge",
});

function fakeCanvasContext() {
    return new Proxy({}, { get: () => () => ({ addColorStop() {}, width: 0 }), set: () => true });
}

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

describe("Panel", () => {
    let panel;

    beforeEach(() => {
        localStorage.clear();
        vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(fakeCanvasContext);
        document.body.innerHTML = "";
        const roots = {};
        for (const [name, id] of Object.entries(ROOT_IDS)) {
            roots[name] = document.createElement("div");
            roots[name].id = id;
            document.body.append(roots[name]);
        }
        panel = new Panel(roots);
    });

    afterEach(() => panel.destroy());

    const stackedClusters = () =>
        [...document.querySelectorAll(".deco-cluster--stacked")].map((el) => el.parentElement.id);

    it("stacks_only_the_disk_gauges", () => {
        panel.applyTopology(TOPOLOGY);
        expect(stackedClusters()).toEqual(["storage-cluster"]);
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
