import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { JSDOM } from "jsdom";
import webpack from "webpack";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { HtmlPagePlugin, renderPage } from "./html_page_plugin.js";

/** These tests run webpack, whose first build takes long on a busy machine. */
const BUILD_TIMEOUT_MS = 30_000;

const TEMPLATE = [
    "<html><head><title>{{title}}</title></head>",
    '<body><!-- demo:start --><a href="{{returnUrl}}">Return</a><!-- demo:end --></body></html>',
].join("");

function render(template, { demo = false, returnUrl = "/", scripts = ["/main.js"] } = {}) {
    return renderPage(template, { demo, values: { title: "Watch Dog", returnUrl }, scripts });
}

describe("renderPage", () => {
    it("adds_the_scripts_and_drops_demo_markup_from_the_normal_page", () => {
        expect(render(TEMPLATE, { scripts: ["/runtime.js", "/main.js"] })).toBe(
            "<html><head><title>Watch Dog</title>" +
                '<script type="module" src="/runtime.js"></script>' +
                '<script type="module" src="/main.js"></script></head><body></body></html>'
        );
    });

    it("keeps_demo_markup_in_the_demo_page", () => {
        const page = render(TEMPLATE, { demo: true, returnUrl: "/home/" });
        expect(page).toContain('<body><a href="/home/">Return</a></body>');
    });

    it.each([
        ["/p?x=$$y", "/p?x=$$y"],
        ["/p?x=$&z", "/p?x=$&amp;z"],
        ["/p?x=$'", "/p?x=$&#39;"],
        ["/p?x={{title}}", "/p?x={{title}}"],
        ["/p?x={{y", "/p?x={{y"],
        ["/x?a=1&copy;=2&lt;z", "/x?a=1&amp;copy;=2&amp;lt;z"],
        ["/&#47;other.example/", "/&amp;#47;other.example/"],
        ['/"><b>', "/&quot;&gt;&lt;b&gt;"],
    ])("escapes_the_url_%s_for_html", (returnUrl, escaped) => {
        expect(render(TEMPLATE, { demo: true, returnUrl })).toContain(`href="${escaped}"`);
    });

    it.each(["/x?a=1&copy;=2&lt;z", "/&#47;other.example/", "/p?x=$&z&amp;y", "/p?x=$'"])(
        "links_to_exactly_the_url_%s",
        (returnUrl) => {
            const page = render(TEMPLATE, { demo: true, returnUrl });
            const link = new JSDOM(page).window.document.querySelector("a");
            expect(link.getAttribute("href")).toBe(returnUrl);
        }
    );

    it("inserts_script_urls_with_dollar_patterns_unchanged", () => {
        expect(render(TEMPLATE, { scripts: ["/$&/main.js"] })).toContain('src="/$&/main.js"');
    });

    it.each([
        ["an_unknown_placeholder", "<head></head>{{nope}}", /unknown placeholder \{\{nope\}\}/],
        ["an_inherited_property", "<head></head>{{toString}}", /unknown placeholder/],
        ["a_malformed_placeholder", "<head></head>{{ title }}", /malformed placeholder/],
        ["an_unclosed_demo_block", "<head></head><!-- demo:start -->", /unpaired demo marker/],
        ["a_stray_demo_end", "<head></head><!-- demo:end -->", /unpaired demo marker/],
        ["a_missing_head_end", "<body>{{title}}</body>", /no <\/head>/],
    ])("rejects_%s", (_name, template, message) => {
        expect(() => render(template)).toThrow(message);
    });
});

describe("HtmlPagePlugin", { timeout: BUILD_TIMEOUT_MS }, () => {
    let dir;

    beforeEach(() => {
        dir = fs.mkdtempSync(path.join(os.tmpdir(), "html-page-plugin-"));
        fs.writeFileSync(path.join(dir, "main.js"), "globalThis.started = true;");
    });

    afterEach(() => {
        fs.rmSync(dir, { recursive: true, force: true });
    });

    function build(template) {
        const templatePath = path.join(dir, "index.html");
        fs.writeFileSync(templatePath, template);
        const compiler = webpack({
            mode: "production",
            context: dir,
            entry: { main: "./main.js" },
            output: {
                path: path.join(dir, "dist"),
                filename: "[name].[contenthash].js",
                publicPath: "/panel/",
            },
            plugins: [
                new HtmlPagePlugin({
                    template: templatePath,
                    filename: "index.html",
                    demo: false,
                    values: { title: "Watch Dog", returnUrl: "/" },
                }),
            ],
        });
        return new Promise((resolve, reject) => {
            compiler.run((err, stats) => {
                compiler.close((closeErr) =>
                    err || closeErr ? reject(err || closeErr) : resolve(stats)
                );
            });
        });
    }

    it("references_the_emitted_script_below_the_public_path", async () => {
        const stats = await build(TEMPLATE);
        expect(stats.hasErrors()).toBe(false);

        const page = fs.readFileSync(path.join(dir, "dist", "index.html"), "utf8");
        const [, script] = /src="?\/panel\/(main\.[0-9a-f]+\.js)/.exec(page);
        expect(fs.existsSync(path.join(dir, "dist", script))).toBe(true);
        expect(stats.compilation.fileDependencies.has(path.join(dir, "index.html"))).toBe(true);
    });

    it("fails_the_build_when_the_template_is_broken", async () => {
        const stats = await build("<head></head>{{nope}}");
        expect(stats.compilation.errors.map((err) => err.message)).toEqual([
            "HtmlPagePlugin: page template uses the unknown placeholder {{nope}}",
        ]);
    });
});
