"use strict";

/**
 * Tells whether the engine was built before the newest release in the history of the
 * checkout changed it. An engine built before a change cannot contain it. Copying a
 * file can only make it look newer, so a wrong file time hides the message but does
 * not cause one.
 */

const { execFile } = require("child_process");
const fs = require("fs");
const path = require("path");
const { promisify } = require("util");

const run = promisify(execFile);

const GIT_TIMEOUT_MS = 5_000;
const RELEASE_TAG = /^v\d+\.\d+\.\d+$/;
const ENGINE_SOURCES = ["engine/src", "engine/Cargo.lock"];
const DOWNLOAD_URL = "https://github.com/Z-Oleksandr/watch_dog/releases/download";

/**
 * Release archives by `platform-arch`. Windows is missing on purpose: the file times in
 * a zip archive depend on the time zone.
 */
const RELEASED_ENGINES = Object.freeze({
    "linux-x64": { archive: "engine-linux-x86_64", dir: "engine/app_linux" },
    "darwin-arm64": { archive: "engine-macos-arm64", dir: "engine/app_macos" },
});

/**
 * @param {object} options
 * @param {"prebuilt"|"source"} options.mode
 * @param {string} options.engineFile
 * @param {string} options.projectDir
 * @param {string} [options.target] platform and processor, as in `linux-x64`
 * @param {NodeJS.ProcessEnv} [options.env]
 * @param {number} [options.gitTimeoutMs]
 * @returns {Promise<string | null>} the message for the user, or null
 * @throws {Error} when git or a file cannot be read
 */
async function outdatedEngineMessage({
    mode,
    engineFile,
    projectDir,
    target = `${process.platform}-${process.arch}`,
    env = process.env,
    gitTimeoutMs = GIT_TIMEOUT_MS,
}) {
    const released = RELEASED_ENGINES[target];
    if (!fs.existsSync(path.join(projectDir, ".git")) || (mode === "prebuilt" && !released)) {
        return null;
    }
    const git = gitIn(projectDir, env, gitTimeoutMs);
    const builtAtMs = (await fs.promises.stat(engineFile)).mtimeMs;
    const release = await newestRelease(git);
    if (!release || builtAtMs >= release.engineChangedAtMs) {
        return null;
    }
    if (mode === "source" && !(await hasNewerSource(engineFile, builtAtMs))) {
        return null;
    }
    const [place, command] =
        mode === "source"
            ? ["engine/", "cargo build --release"]
            : ["the project folder", downloadCommand(release.tag, released)];
    return (
        `the engine was built before release ${release.tag}. ` +
        `To update it, run this in ${place} and start the app again: ${command}`
    );
}

/** `GIT_ALLOW_PROTOCOL` keeps git off the network in a partial clone. */
function gitIn(projectDir, env, timeout) {
    return async (...args) => {
        const { stdout } = await run("git", ["-C", projectDir, ...args], {
            env: { ...env, GIT_ALLOW_PROTOCOL: "none" },
            timeout,
            killSignal: "SIGKILL",
            windowsHide: true,
        });
        return stdout.trim();
    };
}

/**
 * Finds the newest release in the history of the checkout and when it last changed the
 * engine. `--first-parent` dates a change by its merge. A shallow clone has no reliable
 * dates.
 */
async function newestRelease(git) {
    if ((await git("rev-parse", "--is-shallow-repository")) !== "false") {
        return null;
    }
    const tag = await git(
        "for-each-ref",
        "--merged=HEAD",
        "--sort=-v:refname",
        "--count=1",
        "--format=%(refname:lstrip=2)",
        "refs/tags/v[0-9]*"
    );
    if (!RELEASE_TAG.test(tag)) {
        return null;
    }
    const history = ["rev-list", "--timestamp", "--first-parent", "--max-count=1"];
    const change = await git(...history, `refs/tags/${tag}`, "--", ...ENGINE_SOURCES);
    return change ? { tag, engineChangedAtMs: Number.parseInt(change, 10) * 1000 } : null;
}

/** Cargo lists the files an engine was built from in `engine.d`, with spaces escaped. */
async function hasNewerSource(engineFile, builtAtMs) {
    const list = await fs.promises.readFile(engineFile.replace(/(\.exe)?$/, ".d"), "utf8");
    const files = list
        .slice(list.indexOf(": ") + 2)
        .trim()
        .split(/(?<!\\) /)
        .map((file) => file.replaceAll("\\ ", " "));
    return files.some((file) => fs.statSync(file, { throwIfNoEntry: false })?.mtimeMs > builtAtMs);
}

function downloadCommand(tag, { archive, dir }) {
    return `curl -fL ${DOWNLOAD_URL}/${tag}/${archive}-${tag}.tar.gz | tar -xz -C ${dir}`;
}

module.exports = { outdatedEngineMessage };
