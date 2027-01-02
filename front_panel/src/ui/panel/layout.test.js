import { describe, expect, it } from "vitest";

import { gpuClusterOptions, gpuLabels, tempAlertAt, tempClusterOptions } from "./layout.js";

describe("tempAlertAt", () => {
    it("alerts_at_90_for_a_sensor_with_a_high_critical_value", () => {
        expect(tempAlertAt(110)).toBe(90);
    });

    it("alerts_at_the_red_zone_for_a_sensor_with_a_low_critical_value", () => {
        expect(tempAlertAt(80)).toBe(68);
    });

    it("alerts_at_90_without_a_critical_value", () => {
        expect(tempAlertAt(null)).toBe(90);
    });
});

describe("tempClusterOptions", () => {
    const group = (critical) => ({ name: "g", display: "G", indices: [0], critical });

    it("gives_each_member_its_own_alert_threshold", () => {
        const options = tempClusterOptions([group(110), group(80)]);
        expect(options.members.map((m) => m.alertAt)).toEqual([90, 68]);
    });

    it("lets_a_multi_group_summary_alert_from_its_members", () => {
        const options = tempClusterOptions([group(110), group(80)]);
        expect(options.summary).toMatchObject({ alertAt: null, alertFromMembers: true });
    });

    it("gives_a_single_group_summary_that_group_threshold", () => {
        expect(tempClusterOptions([group(80)]).summary.alertAt).toBe(68);
    });
});

describe("gpuLabels", () => {
    const labels = (...names) => gpuLabels(names.map((name) => ({ name })));

    it("names_the_model_without_its_maker", () => {
        expect(
            labels(
                "NVIDIA GeForce RTX 4090",
                "AMD Radeon RX 7600",
                "AMD Instinct MI210",
                "Apple M1 Max"
            )
        ).toEqual(["RTX 4090", "RX 7600", "Instinct MI210", "M1 Max"]);
    });

    it("numbers_equal_and_unknown_models_by_position", () => {
        expect(labels("NVIDIA A100", null, "NVIDIA A100", " ")).toEqual([
            "A100 #0",
            "GPU 1",
            "A100 #2",
            "GPU 3",
        ]);
    });

    it("keeps_every_label_within_14_characters_and_its_number", () => {
        const long = "NVIDIA RTX PRO 6000 Blackwell Server Edition";
        expect(labels(long)).toEqual(["RTX PRO 6000 …"]);
        expect(labels(long, long)).toEqual(["RTX PRO 60… #0", "RTX PRO 60… #1"]);
    });
});

describe("gpuClusterOptions", () => {
    it("calls_the_summary_of_several_gpus_the_busiest", () => {
        const summaries = [1, 2].map(
            (count) => gpuClusterOptions(Array(count).fill({ name: null })).summary.label
        );
        expect(summaries).toEqual(["GPU", "Busiest"]);
    });
});
