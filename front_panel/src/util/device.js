const MOBILE_UA = /Mobi|Android|webOS|iPhone|iPad|iPod|BlackBerry|IEMobile|Opera Mini/i;

export function isMobile() {
    return MOBILE_UA.test(globalThis.navigator ? navigator.userAgent : "");
}

export function prefersReducedMotion() {
    return Boolean(globalThis.matchMedia && matchMedia("(prefers-reduced-motion: reduce)").matches);
}

/** Whether any pointer is a finger, also on a laptop or tablet that has a mouse as well. */
export function hasTouch() {
    return Boolean(globalThis.matchMedia && matchMedia("(any-pointer: coarse)").matches);
}

export function isDocumentHidden() {
    return Boolean(globalThis.document && document.visibilityState === "hidden");
}

/** Whether a pointer event comes with the main mouse button, a finger or a pen pressed. */
export function isMainButtonDown(event) {
    return (event.buttons & 1) !== 0;
}
