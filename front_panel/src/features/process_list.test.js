// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createFakePanel } from "../../test/fake_panel.js";
import { PRESS_DELAY_MS } from "../render/controls/button.js";
import { STATE } from "../transport/socket.js";
import {
    FIRST_LIST_TIMEOUT_MS,
    IGNORED_AFTER_CHANGE_MS,
    NEXT_LIST_TIMEOUT_MS,
} from "./process_list.js";

const DEFAULT_MENU = ["get chart", "clear D2", "reset WS"];
const FUNCTIONS_MENU = ["logging", "docker log", "processes"];
const LIST_MENU = ["by CPU", "by RAM", "stop list"];
const EXT_MENU = ["latest log", "scroll up", "scroll down"];
const START_BY_CPU = ["start_process_list", 0];
const START_BY_RAM = ["start_process_list", 1];
const START_BY_GPU = ["start_process_list", 2];
const STOP = ["stop_process_list", 0];
const LONGER_THAN_A_PRESS_MS = 500;
const DURING_A_PRESS_MS = 100;

describe("process list", () => {
    let panel;

    const settle = (ms = LONGER_THAN_A_PRESS_MS) => vi.advanceTimersByTimeAsync(ms);
    const isShown = () => panel.ctx.processTable.isShown;
    const sent = () => panel.ctx.transport.sent;
    const firstName = () => panel.root.querySelector("tbody tr:not([hidden]) th")?.textContent;
    const arrive = (order, name = "worker") =>
        panel.ctx.stores.processList.set({
            order,
            total: 1,
            unreadable: 0,
            processes: [{ pid: 1, name, cpu: 1, ram: 1, run_time: 1 }],
        });

    async function press(label) {
        panel.press(label);
        await settle();
    }

    async function flip(toggle) {
        toggle.toggle();
        await settle();
    }

    beforeEach(async () => {
        vi.useFakeTimers();
        panel = createFakePanel();
        await flip(panel.functions);
        await press("processes");
    });
    afterEach(() => vi.useRealTimers());

    it("starts_sorted_by_cpu_and_offers_both_orders", () => {
        expect(sent()).toEqual([START_BY_CPU]);
        expect(panel.labels()).toEqual(LIST_MENU);
        expect(isShown()).toBe(true);
    });

    it("shows_the_lists_that_arrive", () => {
        arrive("cpu", "first");
        arrive("cpu", "second");
        expect(firstName()).toBe("second");
    });

    it("asks_for_another_order_and_ignores_a_late_list_of_the_old_one", async () => {
        arrive("cpu", "by-cpu");
        await press("by RAM");
        expect(sent()).toEqual([START_BY_CPU, START_BY_RAM]);
        arrive("ram", "by-ram");
        arrive("cpu", "late");
        expect(firstName()).toBe("by-ram");
    });

    it("marks_an_order_chosen_before_the_first_list", async () => {
        await press("by RAM");
        expect(panel.root.querySelector("[aria-sort]").textContent).toBe("RAM MB");
    });

    it("goes_back_to_the_top_when_the_active_order_is_pressed", async () => {
        arrive("cpu");
        const scroller = panel.root.querySelector(".process-list");
        scroller.scrollTop = 50;
        await press("by CPU");
        expect(scroller.scrollTop).toBe(0);
        expect(sent()).toEqual([START_BY_CPU]);
    });

    it("ends_with_stop_list_and_brings_the_functions_back", async () => {
        arrive("cpu");
        await press("stop list");
        expect(isShown()).toBe(false);
        expect(sent()).toEqual([START_BY_CPU, STOP]);
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
    });

    it("ends_when_functions_is_switched_off", async () => {
        await flip(panel.functions);
        expect(isShown()).toBe(false);
        expect(sent()).toEqual([START_BY_CPU, STOP]);
        expect(panel.labels()).toEqual(DEFAULT_MENU);
    });

    it("ends_when_ext_buttons_is_switched_on", async () => {
        await flip(panel.extButtons);
        expect(isShown()).toBe(false);
        expect(sent()).toEqual([START_BY_CPU, STOP]);
        expect(panel.labels()).toEqual(EXT_MENU);
    });

    it("ends_without_a_request_when_the_connection_is_lost", () => {
        arrive("cpu");
        panel.ctx.transport.changeState(STATE.CLOSED);
        expect(isShown()).toBe(false);
        expect(sent()).toEqual([START_BY_CPU]);
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
    });

    it("says_so_when_an_older_engine_never_answers", async () => {
        await settle(FIRST_LIST_TIMEOUT_MS);
        expect(isShown()).toBe(false);
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
        expect(panel.lines()).toContain(
            "No process list from the engine. It may be an older version."
        );
    });

    it("says_so_when_the_lists_stop_arriving", async () => {
        arrive("cpu");
        await settle(NEXT_LIST_TIMEOUT_MS - 1);
        expect(isShown()).toBe(true);
        await settle(1);
        expect(isShown()).toBe(false);
        expect(panel.lines()).toContain("The process list stopped arriving.");
    });

    it("leaves_nothing_running_after_it_ended", async () => {
        arrive("cpu", "shown");
        await press("stop list");
        arrive("cpu", "late");
        panel.ctx.transport.changeState(STATE.CLOSED);
        await settle(NEXT_LIST_TIMEOUT_MS);
        expect(firstName()).toBe("shown");
        expect(panel.lines()).not.toContain("The process list stopped arriving.");
        expect(vi.getTimerCount()).toBe(0);
    });

    it("does_not_subscribe_again_when_an_order_is_pressed_right_after_stop", async () => {
        panel.press("stop list");
        await settle(DURING_A_PRESS_MS);
        await press("by RAM");
        expect(sent()).toEqual([START_BY_CPU, STOP]);
        expect(isShown()).toBe(false);
    });

    it("does_not_subscribe_again_when_an_order_is_pressed_while_functions_goes_off", async () => {
        panel.functions.toggle();
        await settle(DURING_A_PRESS_MS);
        await press("by RAM");
        expect(sent()).toEqual([START_BY_CPU, STOP]);
        expect(panel.labels()).toEqual(DEFAULT_MENU);
    });

    it.each([
        ["before_the_first_list", false],
        ["with_a_list_on_screen", true],
    ])("does_not_subscribe_again_from_the_ext_buttons_%s", async (_when, hasList) => {
        if (hasList) arrive("cpu");
        panel.extButtons.toggle();
        await settle(DURING_A_PRESS_MS);
        await press("by RAM");
        expect(sent()).toEqual([START_BY_CPU, STOP]);
        expect(isShown()).toBe(false);
        expect(panel.labels()).toEqual(EXT_MENU);
    });

    it("keeps_the_default_buttons_when_the_connection_is_lost_after_it_ended", async () => {
        await flip(panel.functions);
        panel.ctx.transport.changeState(STATE.CLOSED);
        expect(panel.labels()).toEqual(DEFAULT_MENU);
    });

    it("can_be_started_again", async () => {
        arrive("cpu");
        await press("stop list");
        await press("processes");
        expect(sent()).toEqual([START_BY_CPU, STOP, START_BY_CPU]);
        arrive("cpu", "again");
        expect(firstName()).toBe("again");
    });

    it("does_not_start_without_a_connection", async () => {
        await press("stop list");
        panel.ctx.transport.changeState(STATE.CLOSED);
        await press("processes");
        expect(isShown()).toBe(false);
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
        expect(panel.lines()).toContain("No process list: no connection to engine");
    });

    it("announces_start_order_and_end_once_each", async () => {
        const status = panel.root.querySelector('[role="status"]');
        expect(status.textContent).toBe("Process list, sorted by CPU");
        arrive("cpu");
        await press("by RAM");
        expect(status.textContent).toBe("Process list, sorted by RAM");
        await press("stop list");
        expect(status.textContent).toBe("Process list closed");
    });

    describe("with the GPU use of processes", () => {
        const sortLabels = () => panel.labels().slice(0, 2);
        const gpuHeader = () => panel.root.querySelector("thead .process-list__gpu");

        beforeEach(async () => {
            await press("stop list");
            sent().length = 0;
            panel.ctx.stores.topology.set({ has_process_gpu: true });
            await press("processes");
            await settle(IGNORED_AFTER_CHANGE_MS);
        });

        it("offers_the_two_orders_not_in_use_as_their_columns_stand", async () => {
            expect(panel.labels()).toEqual(["sort by GPU", "sort by RAM", "stop list"]);
            await press("sort by GPU");
            expect(sortLabels()).toEqual(["sort by CPU", "sort by RAM"]);
            await press("sort by RAM");
            expect(sortLabels()).toEqual(["sort by CPU", "sort by GPU"]);
            expect(sent()).toEqual([START_BY_CPU, START_BY_GPU, START_BY_RAM]);
        });

        it("shows_the_column_before_and_after_the_first_list", async () => {
            expect(gpuHeader().hidden).toBe(false);
            await press("sort by GPU");
            arrive("gpu", "by-gpu");
            expect([gpuHeader().hidden, firstName()]).toEqual([false, "by-gpu"]);
        });

        it("ignores_the_second_press_of_a_double_click", async () => {
            panel.press("sort by GPU");
            await settle(PRESS_DELAY_MS + DURING_A_PRESS_MS);
            await press("sort by CPU");
            expect(sent()).toEqual([START_BY_CPU, START_BY_GPU]);
            await press("sort by CPU");
            expect(sent()).toEqual([START_BY_CPU, START_BY_GPU, START_BY_CPU]);
        });

        it("accepts_the_other_button_right_after_a_change_of_order", async () => {
            panel.press("sort by GPU");
            await settle(PRESS_DELAY_MS + DURING_A_PRESS_MS);
            await press("sort by RAM");
            expect(sent()).toEqual([START_BY_CPU, START_BY_GPU, START_BY_RAM]);
        });

        it("stops_right_after_a_change_of_order", async () => {
            panel.press("sort by GPU");
            await settle(PRESS_DELAY_MS + DURING_A_PRESS_MS);
            await press("stop list");
            expect(sent()).toEqual([START_BY_CPU, START_BY_GPU, STOP]);
            expect(panel.labels()).toEqual(FUNCTIONS_MENU);
        });
    });

    it("announces_why_it_ended_by_itself", async () => {
        const status = panel.root.querySelector('[role="status"]');
        await settle(FIRST_LIST_TIMEOUT_MS);
        expect(status.textContent).toMatch(/^No process list from the engine/);
        await press("processes");
        panel.ctx.transport.changeState(STATE.CLOSED);
        expect(status.textContent).toMatch(/no connection to engine$/);
    });
});
