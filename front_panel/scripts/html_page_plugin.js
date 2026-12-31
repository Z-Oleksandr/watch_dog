"use strict";

const fs = require("fs");

const PLUGIN_NAME = "HtmlPagePlugin";
const DEMO_BLOCK = /<!-- demo:start -->([\s\S]*?)<!-- demo:end -->/g;
const PLACEHOLDER = /\{\{(\w+)\}\}/g;
const HEAD_END = "</head>";
const HTML_ENTITIES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };

/**
 * Fills the page template: `{{name}}` becomes `values.name`, and the markup
 * between `<!-- demo:start -->` and `<!-- demo:end -->` is kept in the demo
 * build only. Values are escaped, so they are safe in text and quoted attributes.
 *
 * @param {string} template
 * @param {{ demo: boolean, values: Record<string, string>, scripts: string[] }} page
 *   `scripts` are the URLs of the module scripts, added at the end of the head.
 * @returns {string}
 * @throws {Error} when the template would leave a marker or placeholder in the page.
 */
function renderPage(template, { demo, values, scripts }) {
    const markup = template.replace(DEMO_BLOCK, (_block, content) => (demo ? content : ""));
    assertRenderable(markup, values);

    const tags = scripts.map((url) => `<script type="module" src="${url}"></script>`).join("");
    return markup
        .replace(HEAD_END, () => tags + HEAD_END)
        .replace(PLACEHOLDER, (_placeholder, name) => escapeHtml(values[name]));
}

function escapeHtml(value) {
    return value.replace(/[&<>"']/g, (char) => HTML_ENTITIES[char]);
}

function assertRenderable(markup, values) {
    if (markup.includes("<!-- demo:")) {
        throw new Error("page template has an unpaired demo marker");
    }
    if (!markup.includes(HEAD_END)) {
        throw new Error(`page template has no ${HEAD_END} to add the scripts to`);
    }
    for (const [placeholder, name] of markup.matchAll(PLACEHOLDER)) {
        if (!Object.hasOwn(values, name)) {
            throw new Error(`page template uses the unknown placeholder ${placeholder}`);
        }
    }
    if (/\{\{|\}\}/.test(markup.replace(PLACEHOLDER, ""))) {
        throw new Error("page template has a malformed placeholder");
    }
}

/**
 * Webpack plugin that writes the page with the hashed script names of the
 * build. It emits at the same stage as other HTML plugins do, so webpack's own
 * minimizer still processes the page and content hashes are still updated.
 */
class HtmlPagePlugin {
    /**
     * @param {object} options
     * @param {string} options.template Absolute path of the page template.
     * @param {string} options.filename Output file, relative to the output folder.
     * @param {boolean} options.demo
     * @param {Record<string, string>} options.values
     */
    constructor({ template, filename, demo, values }) {
        this.template = template;
        this.filename = filename;
        this.demo = demo;
        this.values = values;
    }

    apply(compiler) {
        const { Compilation, WebpackError, sources } = compiler.webpack;

        compiler.hooks.thisCompilation.tap(PLUGIN_NAME, (compilation) => {
            compilation.fileDependencies.add(this.template);

            const stage = Compilation.PROCESS_ASSETS_STAGE_OPTIMIZE_INLINE;
            compilation.hooks.processAssets.tap({ name: PLUGIN_NAME, stage }, () => {
                try {
                    const page = renderPage(fs.readFileSync(this.template, "utf8"), {
                        demo: this.demo,
                        values: this.values,
                        scripts: entryScripts(compilation),
                    });
                    compilation.emitAsset(this.filename, new sources.RawSource(page));
                } catch (err) {
                    compilation.errors.push(new WebpackError(`${PLUGIN_NAME}: ${err.message}`));
                }
            });
        });
    }
}

function entryScripts(compilation) {
    const publicPath = compilation.getAssetPath(compilation.outputOptions.publicPath, {});
    const files = [...compilation.entrypoints.values()].flatMap((entry) => entry.getFiles());
    return [...new Set(files)]
        .filter((file) => file.endsWith(".js"))
        .map((file) => publicPath + file);
}

module.exports = { HtmlPagePlugin, renderPage };
