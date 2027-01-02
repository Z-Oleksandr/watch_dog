import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { outdatedEngineMessage } from "./outdated_engine.js";

const PREBUILT_MESSAGE =
    "the engine was built before release v1.1.0. " +
    "To update it, run this in the project folder and start the app again: " +
    "curl -fL https://github.com/Z-Oleksandr/watch_dog/releases/download/v1.1.0/" +
    "engine-linux-x86_64-v1.1.0.tar.gz | tar -xz -C engine/app_linux";
const SOURCE_MESSAGE =
    "the engine was built before release v1.1.0. " +
    "To update it, run this in engine/ and start the app again: cargo build --release";

/** The history has one commit per hour, from hour 1 on. */
function atHour(hour) {
    return new Date(Date.UTC(2026, 0, 1, hour));
}

describe("outdatedEngineMessage", { timeout: 30_000 }, () => {
    let root;
    let dir;
    let env;

    beforeEach(() => {
        root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "outdated engine-")));
        dir = path.join(root, "watch_dog");
        env = {
            PATH: process.env.PATH,
            GIT_CONFIG_GLOBAL: path.join(root, "no_config"),
            GIT_CONFIG_NOSYSTEM: "1",
        };
        fs.mkdirSync(dir);
        git(["init", "-q", "-b", "main"]);
        commit(1, "engine/src/main.rs", "one");
        git(["tag", "v1.0.0"]);
    });

    afterEach(() => {
        fs.rmSync(root, { recursive: true, force: true });
    });

    function git(args, { cwd = dir, hour = 0 } = {}) {
        const date = atHour(hour).toISOString();
        const person = { name: "test", email: "test@example.invalid" };
        return execFileSync("git", args, {
            cwd,
            stdio: "pipe",
            env: {
                ...env,
                GIT_AUTHOR_NAME: person.name,
                GIT_AUTHOR_EMAIL: person.email,
                GIT_AUTHOR_DATE: date,
                GIT_COMMITTER_NAME: person.name,
                GIT_COMMITTER_EMAIL: person.email,
                GIT_COMMITTER_DATE: date,
            },
        });
    }

    function write(file, content, hour) {
        const target = path.join(dir, file);
        fs.mkdirSync(path.dirname(target), { recursive: true });
        fs.writeFileSync(target, content);
        fs.utimesSync(target, atHour(hour), atHour(hour));
        return target;
    }

    function commit(hour, file, content) {
        write(file, content, hour);
        git(["add", file]);
        git(["commit", "-q", "-m", `change ${file}`], { hour });
    }

    function releaseEngineChange() {
        commit(5, "engine/src/main.rs", "two");
        git(["tag", "v1.1.0"]);
    }

    function prebuilt(builtAt, options = {}) {
        const engineFile = write("engine/app_linux/engine", "", builtAt);
        return outdatedEngineMessage({
            mode: "prebuilt",
            engineFile,
            projectDir: dir,
            target: "linux-x64",
            env,
            ...options,
        });
    }

    function selfBuilt(builtAt, { sourceAt, name = "engine" }) {
        const source = write("engine/src/main.rs", "two", sourceAt);
        const engineFile = write(`engine/target/release/${name}`, "", builtAt);
        const escaped = [engineFile, source].map((file) => file.replaceAll(" ", "\\ "));
        write("engine/target/release/engine.d", `${escaped[0]}: /gone.rs ${escaped[1]}\n`, builtAt);
        return outdatedEngineMessage({ mode: "source", engineFile, projectDir: dir, env });
    }

    it("reports_a_prebuilt_engine_from_before_the_released_change", async () => {
        releaseEngineChange();
        expect(await prebuilt(4)).toBe(PREBUILT_MESSAGE);
    });

    it("is_silent_with_the_engine_of_the_newest_release", async () => {
        releaseEngineChange();
        expect(await prebuilt(6)).toBeNull();
    });

    it("dates_a_change_by_its_merge", async () => {
        git(["checkout", "-q", "-b", "feat/engine"]);
        commit(2, "engine/src/main.rs", "two");
        git(["checkout", "-q", "main"]);
        git(["merge", "-q", "--no-ff", "-m", "Merge", "feat/engine"], { hour: 5 });
        git(["tag", "v1.1.0"]);
        expect(await prebuilt(4)).toBe(PREBUILT_MESSAGE);
    });

    it("is_silent_when_the_newer_release_did_not_change_the_engine", async () => {
        commit(5, "front_panel/src/main.js", "page");
        git(["tag", "v1.1.0"]);
        expect(await prebuilt(4)).toBeNull();
    });

    it("is_silent_about_a_change_that_is_not_released", async () => {
        commit(5, "engine/src/main.rs", "two");
        expect(await prebuilt(4)).toBeNull();
    });

    it("is_silent_about_a_release_outside_the_history_of_the_checkout", async () => {
        releaseEngineChange();
        git(["checkout", "-q", "v1.0.0"]);
        expect(await prebuilt(4)).toBeNull();
    });

    it("takes_the_highest_version_not_the_last_in_the_alphabet", async () => {
        git(["tag", "v1.9.0"]);
        commit(5, "engine/src/main.rs", "two");
        git(["tag", "v1.10.0"]);
        expect(await prebuilt(4)).toContain("before release v1.10.0.");
    });

    it("is_silent_without_release_tags", async () => {
        git(["tag", "-d", "v1.0.0"]);
        expect(await prebuilt(0)).toBeNull();
    });

    it("is_silent_about_tags_that_are_no_release", async () => {
        releaseEngineChange();
        git(["tag", "v2-try"]);
        expect(await prebuilt(4)).toBeNull();
    });

    it("is_silent_in_a_shallow_clone", async () => {
        releaseEngineChange();
        commit(9, "front_panel/src/main.js", "page");
        git(["tag", "v1.2.0"]);
        const source = `file://${dir}`;
        dir = path.join(root, "shallow");
        git(["clone", "-q", "--depth", "1", "--branch", "v1.2.0", source, dir], { cwd: root });
        expect(await prebuilt(6)).toBeNull();
    });

    it("reports_an_engine_from_before_a_released_update_of_its_crates", async () => {
        commit(5, "engine/Cargo.lock", "crates");
        git(["tag", "v1.1.0"]);
        expect(await prebuilt(4)).toBe(PREBUILT_MESSAGE);
    });

    it("rejects_instead_of_fetching_what_a_partial_clone_lacks", async () => {
        releaseEngineChange();
        git(["config", "uploadpack.allowFilter", "true"]);
        const source = `file://${dir}`;
        dir = path.join(root, "partial");
        git(["clone", "-q", "--filter=tree:0", source, dir], { cwd: root });
        await expect(prebuilt(4)).rejects.toThrow(/transport 'file' not allowed/);
    });

    it("is_silent_in_an_unpacked_release", async () => {
        releaseEngineChange();
        fs.rmSync(path.join(dir, ".git"), { recursive: true });
        expect(await prebuilt(4)).toBeNull();
    });

    it("is_silent_in_an_unpacked_release_inside_another_repository", async () => {
        releaseEngineChange();
        const engineFile = write("inner/engine/app_linux/engine", "", 4);
        expect(await prebuilt(4, { engineFile, projectDir: path.join(dir, "inner") })).toBeNull();
    });

    it.each(["win32-x64", "linux-arm64", "darwin-x64"])(
        "is_silent_about_a_prebuilt_engine_on_%s",
        async (target) => {
            releaseEngineChange();
            expect(await prebuilt(4, { target })).toBeNull();
        }
    );

    it("names_the_macos_archive_on_macos", async () => {
        releaseEngineChange();
        expect(await prebuilt(4, { target: "darwin-arm64" })).toContain(
            "engine-macos-arm64-v1.1.0.tar.gz | tar -xz -C engine/app_macos"
        );
    });

    it("reports_a_self_built_engine_older_than_release_and_source", async () => {
        releaseEngineChange();
        expect(await selfBuilt(4, { sourceAt: 6 })).toBe(SOURCE_MESSAGE);
    });

    it("finds_the_list_of_source_files_of_a_windows_engine", async () => {
        releaseEngineChange();
        expect(await selfBuilt(4, { sourceAt: 6, name: "engine.exe" })).toBe(SOURCE_MESSAGE);
    });

    it("is_silent_when_the_engine_was_built_before_the_commit_from_the_same_source", async () => {
        releaseEngineChange();
        expect(await selfBuilt(4, { sourceAt: 3 })).toBeNull();
    });

    it("is_silent_when_only_the_file_times_of_the_source_are_newer", async () => {
        releaseEngineChange();
        expect(await selfBuilt(6, { sourceAt: 8 })).toBeNull();
    });

    it("rejects_without_git_on_the_path", async () => {
        releaseEngineChange();
        await expect(prebuilt(4, { env: { PATH: root } })).rejects.toThrow(/ENOENT/);
    });

    it("rejects_in_a_checkout_of_another_user", async () => {
        releaseEngineChange();
        const otherOwner = { ...env, GIT_TEST_ASSUME_DIFFERENT_OWNER: "1" };
        await expect(prebuilt(4, { env: otherOwner })).rejects.toThrow(/dubious ownership/);
    });

    it("gives_up_on_a_git_that_hangs", async () => {
        releaseEngineChange();
        fs.writeFileSync(path.join(root, "git"), "#!/bin/sh\nexec sleep 60\n", { mode: 0o755 });
        const hanging = { env: { PATH: `${root}:${env.PATH}` }, gitTimeoutMs: 50 };
        await expect(prebuilt(4, hanging)).rejects.toMatchObject({ killed: true });
    });
});
