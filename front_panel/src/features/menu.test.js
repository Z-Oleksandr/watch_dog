// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createFakePanel } from "../../test/fake_panel.js";
import { openChartWindow } from "../render/chart/log_chart.js";

vi.mock("../render/chart/log_chart.js", () => ({ openChartWindow: vi.fn() }));

const DEFAULT_MENU = ["get chart", "clear D2", "reset WS"];
const FUNCTIONS_MENU = ["logging", "docker log", "processes"];
const EXT_MENU = ["latest log", "scroll up", "scroll down"];
const PICKER = ["+", "-", "select"];
const DURING_A_PRESS_MS = 100;
const JUST_AFTER_A_FLIP_MS = 250;
const LONGER_THAN_A_PRESS_MS = 500;
const LONGER_THAN_A_START_MS = 1500;
const LONGER_THAN_A_REQUEST_MS = 6000;

describe("menu", () => {
    let panel;

    const settle = (ms = LONGER_THAN_A_PRESS_MS) => vi.advanceTimersByTimeAsync(ms);
    const answer = async (store, frame) => {
        panel.ctx.stores[store].set(frame);
        await settle(0);
    };

    async function switchOn(toggle) {
        toggle.toggle();
        await settle();
    }

    async function loadContainers() {
        await switchOn(panel.functions);
        panel.press("docker log");
        await settle(LONGER_THAN_A_START_MS);
    }

    beforeEach(() => {
        vi.useFakeTimers();
        panel = createFakePanel();
    });
    afterEach(() => vi.useRealTimers());

    it("shows_the_functions_while_their_switch_is_on", async () => {
        await switchOn(panel.functions);
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
        panel.functions.toggle();
        await settle();
        expect(panel.labels()).toEqual(DEFAULT_MENU);
    });

    it("returns_to_the_functions_after_a_container_was_picked", async () => {
        await loadContainers();
        await answer("containerList", { list: { 0: "blog" } });
        expect(panel.labels()).toEqual(PICKER);
        panel.press("select");
        await settle();
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
    });

    it("returns_to_the_functions_when_no_container_list_arrives", async () => {
        await loadContainers();
        await settle(LONGER_THAN_A_REQUEST_MS);
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
    });

    it("does_not_start_a_function_left_during_its_start_delay", async () => {
        await switchOn(panel.functions);
        panel.press("docker log");
        await settle();
        panel.functions.toggle();
        await settle(LONGER_THAN_A_START_MS);
        expect(panel.ctx.transport.sent).toEqual([]);
    });

    it("starts_only_the_last_of_two_functions_pressed_in_a_row", async () => {
        await switchOn(panel.functions);
        panel.press("docker log");
        await settle();
        panel.press("logging");
        await settle(LONGER_THAN_A_START_MS);
        expect(panel.ctx.transport.sent).toEqual([]);
        expect(panel.labels()).toEqual(["+", "-", "start"]);
    });

    it("ignores_a_container_list_that_arrives_after_functions_was_switched_off", async () => {
        await loadContainers();
        panel.functions.toggle();
        await settle();
        await answer("containerList", { list: { 0: "blog" } });
        expect(panel.labels()).toEqual(DEFAULT_MENU);
        expect(panel.ctx.display.isPending).toBe(false);
    });

    it("keeps_the_ext_buttons_when_a_left_container_request_times_out", async () => {
        await loadContainers();
        await switchOn(panel.extButtons);
        await settle(LONGER_THAN_A_REQUEST_MS);
        expect(panel.labels()).toEqual(EXT_MENU);
        expect(panel.extButtons.state).toBe(true);
        expect(panel.functions.state).toBe(false);
    });

    it("keeps_the_functions_when_a_log_list_arrives_after_they_were_switched_on", async () => {
        panel.press("get chart");
        await settle();
        await switchOn(panel.functions);
        await answer("logList", { log_list: { 0: "first" } });
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
    });

    it("keeps_the_functions_when_chart_data_arrives_after_they_were_switched_on", async () => {
        panel.press("get chart");
        await settle();
        await answer("logList", { log_list: { 0: "first" } });
        panel.press("accept");
        await settle();
        await switchOn(panel.functions);
        await answer("logData", {});
        expect(panel.labels()).toEqual(FUNCTIONS_MENU);
    });

    it("says_nothing_about_a_left_chart_request_that_times_out", async () => {
        panel.press("get chart");
        await settle();
        await switchOn(panel.functions);
        await settle(LONGER_THAN_A_REQUEST_MS);
        expect(panel.lines()).not.toContain("Error getting log list.");
    });

    it("does_not_open_the_latest_log_after_it_was_left", async () => {
        await switchOn(panel.extButtons);
        panel.press("latest log");
        await settle();
        await answer("logList", { log_list: { 0: "first" } });
        panel.extButtons.toggle();
        await settle();
        await answer("logData", { cnr_data: { cpu: [], ram: [] }, net_data: { network: {} } });
        expect(openChartWindow).not.toHaveBeenCalled();
    });

    it.each([
        ["functions", "extButtons", FUNCTIONS_MENU],
        ["extButtons", "functions", EXT_MENU],
    ])("keeps_the_buttons_of_%s_when_%s_is_flipped_on_and_off", async (on, flipped, menu) => {
        await switchOn(panel[on]);
        panel[flipped].toggle();
        await settle(DURING_A_PRESS_MS);
        panel[flipped].toggle();
        await settle();
        expect(panel.labels()).toEqual(menu);
    });

    it.each([
        ["extButtons", "functions", FUNCTIONS_MENU, "docker log", "get_containers"],
        ["functions", "extButtons", EXT_MENU, "latest log", "get_log_list"],
    ])(
        "keeps_a_press_made_right_after_changing_from_%s_to_%s",
        async (from, to, menu, label, request) => {
            await switchOn(panel[from]);
            panel[to].toggle();
            await settle(JUST_AFTER_A_FLIP_MS);
            expect(panel.labels()).toEqual(menu);
            expect(panel[from].state).toBe(false);
            panel.press(label);
            await settle(LONGER_THAN_A_START_MS);
            expect(panel.ctx.transport.sent.map(([type]) => type)).toEqual([request]);
        }
    );

    it("asks_for_no_log_after_the_latest_log_was_left", async () => {
        await switchOn(panel.extButtons);
        panel.press("latest log");
        await settle();
        panel.extButtons.toggle();
        await settle();
        await answer("logList", { log_list: { 0: "first" } });
        expect(panel.ctx.transport.sent.map(([type]) => type)).toEqual(["get_log_list"]);
    });

    it("says_nothing_about_left_chart_data_that_times_out", async () => {
        panel.press("get chart");
        await settle();
        await answer("logList", { log_list: { 0: "first" } });
        panel.press("accept");
        await settle();
        await switchOn(panel.functions);
        await settle(LONGER_THAN_A_REQUEST_MS);
        expect(panel.lines()).not.toContain("Error getting log data");
    });

    it("writes_later_messages_after_a_log_choice_was_left_through_ext_buttons", async () => {
        panel.ctx.transport.reconnect = vi.fn();
        panel.press("get chart");
        await settle();
        await answer("logList", { log_list: { 0: "first" } });
        await switchOn(panel.extButtons);
        panel.extButtons.toggle();
        await settle();
        panel.press("reset WS");
        await settle();
        expect(panel.lines()).toContain("Resetting WebSocket connection...");
    });

    it("says_nothing_about_a_left_latest_log_request_that_times_out", async () => {
        await switchOn(panel.extButtons);
        panel.press("latest log");
        await settle();
        panel.extButtons.toggle();
        await settle(LONGER_THAN_A_REQUEST_MS);
        expect(panel.lines()).not.toContain("Error getting latest log");
    });

    it.each(["functions", "extButtons"])(
        "cancels_a_log_choice_when_%s_is_switched_on",
        async (name) => {
            panel.press("get chart");
            await settle();
            await answer("logList", { log_list: { 0: "first" } });
            expect(panel.ctx.display.isPending).toBe(true);
            await switchOn(panel[name]);
            expect(panel.ctx.display.isPending).toBe(false);
            expect(panel.lines()).toContain("Canceled");
        }
    );
});
