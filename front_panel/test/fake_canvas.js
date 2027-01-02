import { vi } from "vitest";

/**
 * Gives every canvas a 2D context that accepts all drawing and shows nothing;
 * jsdom has none. Vitest's `restoreMocks` removes it after each test.
 * @param {{ textWidth?: number }} [options]  The width every text measures.
 * @returns {{ texts: string[], lineEnds: [number, number][], rotations: number[] }}
 *     every text written, the end of every line drawn and every rotation since, in order
 */
export function fakeCanvas({ textWidth = 0 } = {}) {
    const texts = [];
    const lineEnds = [];
    const rotations = [];
    const drawn = { width: textWidth, addColorStop() {} };
    const context = new Proxy(
        {
            fillText: (text) => texts.push(text),
            lineTo: (x, y) => lineEnds.push([x, y]),
            rotate: (angle) => rotations.push(angle),
        },
        { get: (own, name) => own[name] ?? (() => drawn), set: () => true }
    );
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(context);
    return { texts, lineEnds, rotations };
}
