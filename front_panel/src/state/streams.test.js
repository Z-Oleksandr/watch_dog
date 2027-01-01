import { describe, expect, it } from "vitest";

import { StreamRegistry } from "./streams.js";

describe("StreamRegistry", () => {
    it("names_a_stream_and_finds_it_again_by_the_container", () => {
        const registry = new StreamRegistry();
        registry.setContainerNames({ 0: "db", 3: "web" });
        const channel = registry.open(3);
        registry.setContainerNames({ 0: "new", 1: "db", 4: "web" });
        expect(registry.open(4)).toBe(channel);
        expect(registry.nameFor(channel)).toBe("web");
        expect(registry.has(channel)).toBe(true);
        expect(registry.size).toBe(1);
    });

    it("gives_another_container_with_the_same_index_its_own_channel", () => {
        const registry = new StreamRegistry();
        registry.setContainerNames({ 0: "db" });
        const channel = registry.open(0);
        registry.setContainerNames({ 0: "new", 1: "db" });
        expect(registry.open(0)).not.toBe(channel);
        expect(registry.nameFor(channel)).toBe("db");
    });

    it("falls_back_to_a_generic_name", () => {
        const registry = new StreamRegistry();
        expect(registry.nameFor(registry.open(5))).toBe("container 5");
    });

    it("forgets_a_closed_stream", () => {
        const registry = new StreamRegistry();
        const first = registry.open(1);
        const second = registry.open(2);
        expect(registry.close(first)).toBe(true);
        expect(registry.close(first)).toBe(false);
        expect(registry.channels()).toEqual([second]);
    });

    it("lists_containers_sorted_by_index", () => {
        const registry = new StreamRegistry();
        registry.setContainerNames({ 10: "j", 2: "b" });
        expect(registry.containers()).toEqual([
            [2, "b"],
            [10, "j"],
        ]);
    });
});
