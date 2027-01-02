"use strict";

const { createHash } = require("crypto");
const fs = require("fs");
const path = require("path");

const PLUGIN_NAME = "PageSourcesPlugin";

/**
 * Lists the source files of a build in the output folder. Not a dotfile, since the
 * release workflow's artifact upload skips hidden files.
 */
const SOURCES_FILE = "sources.json";

const OUTDATED_PAGE_MESSAGE =
    "the page in front_panel/dist was built from other source code than front_panel/src. " +
    "To update it, run this in front_panel/ and start the app again: npm ci && npm run build";

/** @param {Buffer} content */
function sha256(content) {
    return createHash("sha256").update(content).digest("hex");
}

/**
 * Webpack plugin that writes `sources.json`: every file below `sourceDir` that went
 * into the build, as a path relative to it, with the SHA-256 of its content.
 */
class PageSourcesPlugin {
    /** @param {{ sourceDir: string }} options `sourceDir` is an absolute path. */
    constructor({ sourceDir }) {
        this.sourceDir = sourceDir;
    }

    apply(compiler) {
        const { Compilation, sources } = compiler.webpack;

        compiler.hooks.thisCompilation.tap(PLUGIN_NAME, (compilation) => {
            const stage = Compilation.PROCESS_ASSETS_STAGE_ADDITIONAL;
            compilation.hooks.processAssets.tap({ name: PLUGIN_NAME, stage }, () => {
                const hashes = hashUsedSources(this.sourceDir, compilation.fileDependencies);
                compilation.emitAsset(SOURCES_FILE, new sources.RawSource(JSON.stringify(hashes)));
            });
        });
    }
}

/** webpack lists the folders it looked into as well, hence the check for files. */
function hashUsedSources(sourceDir, dependencies) {
    const files = [...dependencies]
        .filter((file) => file.startsWith(sourceDir + path.sep) && fs.statSync(file).isFile())
        .sort();
    return Object.fromEntries(
        files.map((file) => [
            path.relative(sourceDir, file).split(path.sep).join("/"),
            sha256(fs.readFileSync(file)),
        ])
    );
}

/**
 * Tells whether the built page belongs to other source code than the one beside it.
 * Compares contents only, so file times do not matter. A page without a list was built
 * before the list existed. A missing page is left to the host, which warns about it.
 *
 * @param {string} frontPanelDir
 * @returns {Promise<string | null>} the message for the user, or null
 */
async function outdatedPageMessage(frontPanelDir) {
    const distDir = path.join(frontPanelDir, "dist");
    if (!fs.existsSync(path.join(distDir, "index.html"))) {
        return null;
    }
    if (!fs.existsSync(path.join(distDir, SOURCES_FILE))) {
        return OUTDATED_PAGE_MESSAGE;
    }
    const hashes = JSON.parse(await fs.promises.readFile(path.join(distDir, SOURCES_FILE), "utf8"));
    const changed = await Promise.all(
        Object.entries(hashes).map(([file, hash]) =>
            hasOtherContent(path.join(frontPanelDir, "src", file), hash)
        )
    );
    return changed.includes(true) ? OUTDATED_PAGE_MESSAGE : null;
}

/** A file that is gone or cannot be read does not count as changed. */
async function hasOtherContent(file, hash) {
    try {
        return sha256(await fs.promises.readFile(file)) !== hash;
    } catch {
        return false;
    }
}

module.exports = { PageSourcesPlugin, outdatedPageMessage, OUTDATED_PAGE_MESSAGE };
