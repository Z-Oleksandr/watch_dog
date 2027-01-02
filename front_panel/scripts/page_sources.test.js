import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import webpack from "webpack";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { OUTDATED_PAGE_MESSAGE, outdatedPageMessage, PageSourcesPlugin } from "./page_sources.js";

/** These tests run webpack, whose first build takes long on a busy machine. */
const BUILD_TIMEOUT_MS = 30_000;

describe("page sources", { timeout: BUILD_TIMEOUT_MS }, () => {
    let dir;

    beforeEach(() => {
        dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "page-sources-")));
        write("src/main.js", 'import { name } from "./ui/name.js"; globalThis.title = name;');
        write("src/ui/name.js", 'export const name = "Watch Dog";');
        write("src/ui/name.test.js", "throw new Error();");
        write("outside.js", "");
    });

    afterEach(() => {
        fs.rmSync(dir, { recursive: true, force: true });
    });

    function write(file, content) {
        fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
        fs.writeFileSync(path.join(dir, file), content);
    }

    function build() {
        write("dist/index.html", "<html></html>");
        const compiler = webpack({
            mode: "production",
            context: dir,
            entry: ["./src/main.js", "./outside.js"],
            output: { path: path.join(dir, "dist") },
            plugins: [new PageSourcesPlugin({ sourceDir: path.join(dir, "src") })],
        });
        return new Promise((resolve, reject) => {
            compiler.run((err, stats) => {
                const problem = err ?? stats.compilation.errors[0];
                compiler.close(() => (problem ? reject(problem) : resolve()));
            });
        });
    }

    it("lists_only_the_source_files_that_went_into_the_build", async () => {
        await build();
        const list = JSON.parse(fs.readFileSync(path.join(dir, "dist/sources.json"), "utf8"));
        expect(list).toEqual({
            "main.js": expect.stringMatching(/^[0-9a-f]{64}$/),
            "ui/name.js": expect.stringMatching(/^[0-9a-f]{64}$/),
        });
    });

    it("is_silent_after_a_build", async () => {
        await build();
        expect(await outdatedPageMessage(dir)).toBeNull();
    });

    it("reports_a_source_file_with_other_content", async () => {
        await build();
        write("src/ui/name.js", 'export const name = "Watch Cat";');
        expect(await outdatedPageMessage(dir)).toBe(OUTDATED_PAGE_MESSAGE);
    });

    it("is_silent_again_after_the_next_build", async () => {
        await build();
        write("src/ui/name.js", 'export const name = "Watch Cat";');
        await build();
        expect(await outdatedPageMessage(dir)).toBeNull();
    });

    it("ignores_file_times_and_files_the_page_does_not_use", async () => {
        await build();
        const later = new Date(Date.now() + 86_400_000);
        fs.utimesSync(path.join(dir, "src/main.js"), later, later);
        write("src/ui/name.test.js", "");
        write("src/ui/unused.js", "");
        expect(await outdatedPageMessage(dir)).toBeNull();
    });

    it("ignores_a_source_file_that_is_gone", async () => {
        await build();
        fs.rmSync(path.join(dir, "src"), { recursive: true });
        expect(await outdatedPageMessage(dir)).toBeNull();
    });

    it("reports_a_page_built_before_the_list_existed", async () => {
        write("dist/index.html", "<html></html>");
        expect(await outdatedPageMessage(dir)).toBe(OUTDATED_PAGE_MESSAGE);
    });

    it("leaves_a_missing_page_to_the_host", async () => {
        expect(await outdatedPageMessage(dir)).toBeNull();
    });

    it("rejects_on_a_broken_list", async () => {
        await build();
        write("dist/sources.json", "{");
        await expect(outdatedPageMessage(dir)).rejects.toThrow();
    });
});
