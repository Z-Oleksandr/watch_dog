import { vi } from "vitest";

/**
 * Gives an element with a list of lines the sizes that jsdom does not compute:
 * every line as high as `heightOf` says, one below the other, and a scroll
 * position that stays inside its limits. While `isHidden` returns true, every
 * size is 0, as in a browser.
 * @param {HTMLElement} element
 * @param {{ height: number, heightOf: (line: Element) => number,
 *           isHidden?: () => boolean }} layout  Read anew on every use.
 */
export function fakeScrollLayout(element, layout) {
    const isHidden = () => layout.isHidden?.() ?? false;
    const lines = () => [...element.children];
    const heightOf = (line) => (isHidden() ? 0 : layout.heightOf(line));
    const sum = (list) => list.reduce((total, line) => total + heightOf(line), 0);
    let top = 0;
    const limit = () => Math.max(0, sum(lines()) - layout.height);

    Object.defineProperties(element, {
        clientWidth: { get: () => 300 },
        clientHeight: { get: () => (isHidden() ? 0 : layout.height) },
        scrollHeight: { get: () => (isHidden() ? 0 : Math.max(layout.height, sum(lines()))) },
        scrollTop: {
            get: () => (isHidden() ? 0 : Math.min(top, limit())),
            set: (value) => {
                top = Math.max(0, Math.min(value, limit()));
            },
        },
    });
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function () {
        return heightOf(this);
    });
    vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(function () {
        return sum(lines().slice(0, lines().indexOf(this)));
    });
}
