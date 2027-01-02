// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";

import { InfoDisplay } from "./info_display.js";

const FRAME = Object.freeze({
    data_type: 2,
    system_name: "Darwin",
    kernel_version: "25.6.0",
    cpu_arch: "arm64",
    os_version: "26.6.2",
    host_name: "panel.local",
    uptime: 60,
    docker: "29.8.2",
});

function without(field) {
    const { [field]: _dropped, ...rest } = FRAME;
    return rest;
}

describe("InfoDisplay", () => {
    let root;
    let info;

    beforeEach(() => {
        root = document.createElement("section");
        info = new InfoDisplay(root);
    });

    function show(frame) {
        info.render(frame);
        info.reveal();
    }

    const labels = () =>
        [...root.querySelectorAll(".column")].map((column) =>
            [...column.querySelectorAll(".spec-key")].map((key) => key.textContent)
        );
    const rows = () => [...root.querySelectorAll(".column p")].map((p) => p.textContent);
    const reservedRows = () => root.style.getPropertyValue("--spec-rows");

    it("fills_both_columns_evenly_in_wire_order", () => {
        show(FRAME);
        expect(labels()).toEqual([
            ["system name", "kernel version", "os version"],
            ["host name", "uptime", "docker"],
        ]);
    });

    it("writes_the_architecture_after_the_system_name", () => {
        show(FRAME);
        expect(rows()[0]).toBe("system nameDarwin (arm64)");
    });

    it("shows_the_system_name_alone_without_an_architecture", () => {
        show(without("cpu_arch"));
        expect(rows()[0]).toBe("system nameDarwin");
    });

    it("keeps_the_architecture_in_its_own_row_without_a_system_name", () => {
        show(without("system_name"));
        expect(rows()).toContain("cpu archarm64");
        expect(rows()).toHaveLength(6);
    });

    it("gives_the_first_column_the_odd_item", () => {
        show({ ...FRAME, bios: "1.0" });
        expect(labels().map((column) => column.length)).toEqual([4, 3]);
    });

    it("reserves_the_final_row_count_before_any_data_arrives", () => {
        const before = reservedRows();
        show(FRAME);
        expect([before, reservedRows()]).toEqual(["3", "3"]);
    });

    it("grows_when_the_engine_sends_more_fields", () => {
        show({ ...FRAME, bios: "1.0" });
        expect(reservedRows()).toBe("4");
    });

    it("updates_only_the_uptime_of_an_unchanged_frame", () => {
        show(FRAME);
        const column = root.querySelector(".column");
        info.render({ ...FRAME, uptime: 120 });
        expect(root.querySelector(".column")).toBe(column);
    });
});
