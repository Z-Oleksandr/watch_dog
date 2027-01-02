// @vitest-environment jsdom
import { readFileSync } from "node:fs";

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { PROCESS_ORDER } from "../../protocol/messages.js";
import { Display } from "./display.js";
import { ProcessTable } from "./process_table.js";

const PROCESS = Object.freeze({ pid: 7, name: "worker", cpu: 1.5, ram: 1234, run_time: 90 });

const list = (processes, { order = PROCESS_ORDER.CPU, total = 1122, unreadable = 0 } = {}) => ({
    order,
    total,
    unreadable,
    processes,
});

describe("ProcessTable", () => {
    let root;
    let display;
    let table;

    const scroller = () => root.querySelector(".process-list");
    const rows = () => [...root.querySelectorAll("tbody tr")];
    const shownRows = () => rows().filter((row) => !row.hidden);
    const cells = (row) =>
        [...row.children].filter((cell) => !cell.hidden).map((cell) => cell.textContent);
    const headers = () => [...root.querySelectorAll("thead th")].filter((header) => !header.hidden);
    const sorted = () => headers().filter((header) => header.hasAttribute("aria-sort"));

    beforeEach(() => {
        vi.useFakeTimers();
        root = document.createElement("section");
        document.body.replaceChildren(root);
        display = new Display(root, { reducedMotion: true });
        table = new ProcessTable(root);
    });
    afterEach(() => vi.useRealTimers());

    it("is_hidden_until_it_is_opened", () => {
        expect(scroller().hidden).toBe(true);
        table.open(PROCESS_ORDER.CPU);
        expect(scroller().hidden).toBe(false);
    });

    describe("with the stylesheets", () => {
        const styleOf = (selector) => getComputedStyle(root.querySelector(selector));
        const textStyle = (selector) => {
            const { fontFamily, fontSize, lineHeight } = styleOf(selector);
            return { fontFamily, fontSize, lineHeight };
        };

        beforeEach(() => {
            const styles = document.createElement("style");
            styles.textContent = ["deco", "process_list"]
                .map((name) => readFileSync(`public/css/${name}.css`, "utf8"))
                .join("");
            root.append(styles);
        });

        it.each([".display2Rows", ".display2Row"])("has_the_text_style_of_%s", (selector) => {
            expect(textStyle(".process-list")).toEqual(textStyle(selector));
            expect(textStyle(selector)).toMatchObject({ fontSize: "12px", lineHeight: "16.2px" });
        });

        it("has_the_weight_of_the_lines_in_its_cells", () => {
            expect(styleOf(".process-list td").fontWeight).toBe("500");
            expect(styleOf(".display2Row").fontWeight).toBe("500");
        });

        it("takes_the_whole_place_of_the_lines", () => {
            table.open(PROCESS_ORDER.CPU);
            expect(styleOf(".display2Rows").display).toBe("none");
            table.close();
            expect(styleOf(".display2Rows").display).toBe("flex");
        });
    });

    it("covers_the_lines_only_while_it_is_open", () => {
        table.open(PROCESS_ORDER.CPU);
        expect(root.classList.contains("display_2--processes")).toBe(true);
        table.close();
        expect(root.classList.contains("display_2--processes")).toBe(false);
    });

    it("explains_the_scale_while_it_waits_for_the_first_list", () => {
        table.open(PROCESS_ORDER.CPU);
        const waiting = root.querySelector(".process-list__waiting");
        expect(waiting.hidden).toBe(false);
        expect(waiting.textContent).toBe("Reading processes… 100 % = one core");
        table.render(list([PROCESS]));
        expect(waiting.hidden).toBe(true);
    });

    it("shows_a_process_with_its_formatted_values", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS]));
        expect(shownRows().map(cells)).toEqual([["worker", "1.5", "1,234", "1m", "7"]]);
        expect(headers()[0].textContent).toBe("Processes (1,122)");
    });

    it("has_a_gpu_column_after_the_cpu_only_when_asked_to", () => {
        const withGpu = [
            { ...PROCESS, gpu: 61.34 },
            { ...PROCESS, gpu: 0 },
            { ...PROCESS, gpu: null },
            PROCESS,
        ];
        table.open(PROCESS_ORDER.GPU, { hasGpu: true });
        table.render(list(withGpu, { order: PROCESS_ORDER.GPU }));
        expect(shownRows().map((row) => cells(row)[2])).toEqual(["61.3", "0.0", "–", "–"]);
        expect(sorted().map((header) => header.textContent)).toEqual(["GPU %"]);
        table.open(PROCESS_ORDER.CPU);
        table.render(list(withGpu));
        expect(headers().map((header) => header.textContent)).not.toContain("GPU %");
        expect(cells(shownRows()[0])).toHaveLength(5);
    });

    it("says_how_many_processes_cannot_be_ranked", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS], { unreadable: 218 }));
        expect(headers()[0].textContent).toBe("Processes (1,122) 218 hidden");
        expect(headers()[0].title).toContain("may not read 218 processes");
        expect(scroller().classList.contains("process-list--incomplete")).toBe(true);
        table.render(list([PROCESS]));
        expect(headers()[0].textContent).toBe("Processes (1,122)");
        expect(headers()[0].title).toBe("");
        expect(scroller().classList.contains("process-list--incomplete")).toBe(false);
    });

    it("explains_the_gpu_scale_too_where_there_is_one", () => {
        table.open(PROCESS_ORDER.CPU, { hasGpu: true });
        expect(root.querySelector(".process-list__waiting").textContent).toBe(
            "Reading processes… 100 % = one core or one GPU"
        );
    });

    it("explains_the_cpu_scale_and_a_cut_name_in_tooltips", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS]));
        expect(headers()[1].title).toBe("100 % = one core");
        expect(shownRows()[0].children[0].title).toBe("worker");
    });

    it("hands_its_focus_to_the_teleprinter_when_it_closes", () => {
        table.open(PROCESS_ORDER.CPU);
        scroller().focus();
        table.close();
        expect(document.activeElement).toBe(root);
    });

    it("leaves_the_focus_alone_when_it_is_elsewhere", () => {
        const button = document.createElement("button");
        document.body.append(button);
        table.open(PROCESS_ORDER.CPU);
        button.focus();
        table.close();
        expect(document.activeElement).toBe(button);
    });

    it("keeps_zero_apart_from_unknown", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(
            list([
                { ...PROCESS, cpu: 0, ram: 0, run_time: 0 },
                { ...PROCESS, cpu: null, ram: null, run_time: null },
            ])
        );
        expect(shownRows().map((row) => cells(row).slice(1, 4))).toEqual([
            ["0.0", "0", "0s"],
            ["–", "–", "–"],
        ]);
    });

    it("shows_markup_in_a_name_as_text", () => {
        const name = '<img src="x" onerror="alert(1)">';
        table.open(PROCESS_ORDER.CPU);
        table.render(list([{ ...PROCESS, name }]));
        expect(root.querySelector("img")).toBeNull();
        expect(cells(shownRows()[0])[0]).toBe(name);
    });

    it("keeps_its_rows_and_scroll_position_on_a_refresh", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS, { ...PROCESS, pid: 8 }]));
        const before = rows();
        scroller().scrollTop = 50;
        table.render(list([{ ...PROCESS, pid: 9 }]));
        expect(rows()).toEqual(before);
        expect(shownRows()).toHaveLength(1);
        expect(scroller().scrollTop).toBe(50);
    });

    it("leaves_unchanged_cells_alone_on_a_refresh", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS]));
        const [name, cpu] = [...shownRows()[0].children].map((cell) => cell.firstChild);
        table.render(list([{ ...PROCESS, cpu: 2 }]));
        const after = [...shownRows()[0].children].map((cell) => cell.firstChild);
        expect(after[0]).toBe(name);
        expect(after[1]).not.toBe(cpu);
    });

    it("marks_the_sorted_column_and_returns_to_the_top_when_it_changes", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS]));
        expect(sorted().map((header) => header.textContent)).toEqual(["CPU %"]);
        scroller().scrollTop = 50;
        table.render(list([PROCESS], { order: PROCESS_ORDER.RAM }));
        expect(sorted().map((header) => header.textContent)).toEqual(["RAM MB"]);
        expect(scroller().dataset.order).toBe(PROCESS_ORDER.RAM);
        expect(scroller().scrollTop).toBe(0);
    });

    it("opens_again_as_if_for_the_first_time", () => {
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS]));
        table.close();
        table.open(PROCESS_ORDER.CPU);
        expect(shownRows()).toEqual([]);
        expect(headers()[0].textContent).toBe("Processes");
        expect(root.querySelector(".process-list__waiting").hidden).toBe(false);
    });

    it("is_not_read_out_on_a_refresh", () => {
        table.open(PROCESS_ORDER.CPU);
        expect(root.getAttribute("aria-live")).toBe("off");
        expect(scroller().getAttribute("aria-live")).toBe("off");
    });

    it("lets_the_teleprinter_speak_again_only_after_its_rows_are_back", () => {
        table.open(PROCESS_ORDER.CPU);
        table.close();
        expect(root.getAttribute("aria-live")).toBe("off");
        vi.advanceTimersByTime(100);
        expect(root.getAttribute("aria-live")).toBe("polite");
    });

    it("stays_silent_when_it_is_opened_again_right_after_closing", () => {
        table.open(PROCESS_ORDER.CPU);
        table.close();
        table.open(PROCESS_ORDER.CPU);
        vi.advanceTimersByTime(100);
        expect(root.getAttribute("aria-live")).toBe("off");
    });

    it("keeps_earlier_lines_and_those_written_meanwhile", () => {
        display.writeLine("before");
        table.open(PROCESS_ORDER.CPU);
        table.render(list([PROCESS]));
        display.writeLine("meanwhile");
        table.close();
        const lines = [...root.querySelectorAll(".display2Row")].map((row) => row.textContent);
        expect(lines.filter((line) => line !== "")).toEqual(["before", "meanwhile"]);
    });
});
