/** Leaves out fractions of a pixel, which zoomed pages have at the end of a scroll. */
const MIN_HIDDEN_PX = 2;

/**
 * Marks a scrolling column while there is more below its lower edge. It is the only
 * sign of that, as the column shows no scrollbar. deco.css draws it.
 * @param {HTMLElement} column
 */
export function attachScrollHint(column) {
    const hint = document.createElement("span");
    hint.className = "more-below";
    hint.setAttribute("aria-hidden", "true");

    const update = () => {
        const hiddenBelow = column.scrollHeight - column.clientHeight - column.scrollTop;
        hint.classList.toggle("more-below--visible", hiddenBelow >= MIN_HIDDEN_PX);
    };

    column.addEventListener("scroll", update, { passive: true });
    if (globalThis.ResizeObserver) {
        const observer = new ResizeObserver(update);
        [column, ...column.children].forEach((element) => observer.observe(element));
    }
    column.append(hint);
    update();
}
