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

    it("shows_no_members_for_a_single_disk", () => {
        panel.applyTopology({ ...TOPOLOGY, num_disks: 1, disks_space: [500] });
        expect(document.querySelectorAll("#storage-cluster .cluster-member")).toHaveLength(0);
    });
});
