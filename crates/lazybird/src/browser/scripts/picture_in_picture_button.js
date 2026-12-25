// A button over the video under the pointer, which opens the video in a picture-in-picture window. The click on the
// button is the user's click on the page, which the page needs to open the window.
(() => {
    const installed = Symbol.for("lazybird.pictureInPictureButton");
    if (window[installed] || !document.pictureInPictureEnabled) return;
    window[installed] = true;

    // Like Firefox's, the button leaves out short clips, such as animations, and small videos, such as previews.
    const MINIMUM_DURATION = 45;
    const MINIMUM_WIDTH = 200;
    const MINIMUM_HEIGHT = 120;
    const INSET = 8;

    const host = document.createElement("lazybird-picture-in-picture");
    // Ladybird paints an element with the largest z-index, 2147483647, below a video.
    host.style.cssText =
        "all: initial !important; position: fixed !important; z-index: 1000000000 !important; display: none !important;";
    const root = host.attachShadow({ mode: "closed" });
    // Pages that enforce Trusted Types, as YouTube does, reject a string assigned to innerHTML, so the button is built
    // element by element.
    const style = document.createElement("style");
    style.textContent = `
            button {
                all: initial;
                box-sizing: border-box;
                display: flex;
                align-items: center;
                justify-content: center;
                width: 40px;
                height: 32px;
                border-radius: 8px;
                background: rgba(20, 20, 20, 0.75);
                border: 1px solid rgba(255, 255, 255, 0.2);
                cursor: pointer;
                opacity: 0.85;
                transition: opacity 120ms, background 120ms;
            }
            button:hover {
                opacity: 1;
                background: rgba(20, 20, 20, 0.9);
            }
            svg {
                width: 22px;
                height: 17px;
                fill: none;
                stroke: white;
                stroke-width: 2;
            }
            .window {
                fill: white;
                stroke: none;
            }
    `;
    const button = document.createElement("button");
    button.type = "button";
    button.title = "Watch in Picture-in-Picture";
    button.setAttribute("aria-label", "Watch in Picture-in-Picture");
    const SVG = "http://www.w3.org/2000/svg";
    const icon = document.createElementNS(SVG, "svg");
    icon.setAttribute("viewBox", "0 0 40 30");
    for (const [x, y, width, height, rx, className] of [[2, 2, 36, 26, 4, ""], [19, 14, 15, 10, 2, "window"]]) {
        const rect = document.createElementNS(SVG, "rect");
        for (const [name, value] of Object.entries({ x, y, width, height, rx })) rect.setAttribute(name, value);
        if (className) rect.setAttribute("class", className);
        icon.appendChild(rect);
    }
    button.appendChild(icon);
    root.append(style, button);

    let video = null;
    let pointer = null;
    let scheduled = false;

    // A video in a shadow tree shows in the document as its host, so the search goes into open shadow trees.
    const findVideo = (scope, x, y, depth = 0) => {
        for (const element of scope.elementsFromPoint(x, y)) {
            if (element === host) continue;
            if (element instanceof HTMLVideoElement) return element;
            if (element.shadowRoot && element.shadowRoot !== scope && depth < 4) {
                const inner = findVideo(element.shadowRoot, x, y, depth + 1);
                if (inner) return inner;
            }
        }
        return null;
    };

    const qualifies = candidate => {
        if (!candidate || candidate.disablePictureInPicture || candidate === document.pictureInPictureElement) return false;
        const duration = candidate.duration;
        if (!(duration >= MINIMUM_DURATION)) return false;
        const rect = candidate.getBoundingClientRect();
        return rect.width >= MINIMUM_WIDTH && rect.height >= MINIMUM_HEIGHT;
    };

    const hide = () => {
        video = null;
        host.style.setProperty("display", "none", "important");
    };

    const show = candidate => {
        video = candidate;
        if (!host.isConnected) document.documentElement.appendChild(host);
        const rect = candidate.getBoundingClientRect();
        const top = Math.max(rect.top, 0) + (Math.min(rect.bottom, innerHeight) - Math.max(rect.top, 0)) / 2 - 16;
        host.style.setProperty("left", `${Math.min(rect.right, innerWidth) - 40 - INSET}px`, "important");
        host.style.setProperty("top", `${top}px`, "important");
        host.style.setProperty("display", "block", "important");
    };

    const update = () => {
        scheduled = false;
        if (!pointer) return hide();
        const candidate = findVideo(document, pointer.x, pointer.y);
        if (qualifies(candidate)) show(candidate);
        else hide();
    };

    const schedule = () => {
        if (scheduled) return;
        scheduled = true;
        requestAnimationFrame(update);
    };

    addEventListener("pointermove", event => {
        pointer = { x: event.clientX, y: event.clientY };
        schedule();
    }, { capture: true, passive: true });
    document.documentElement.addEventListener("pointerleave", () => {
        pointer = null;
        schedule();
    }, { passive: true });
    addEventListener("scroll", schedule, { capture: true, passive: true });
    addEventListener("resize", schedule, { passive: true });
    addEventListener("enterpictureinpicture", hide, { capture: true });

    // The page must not see the button's clicks as clicks on itself.
    for (const type of ["pointerdown", "pointerup", "mousedown", "mouseup", "click", "dblclick", "contextmenu"]) {
        host.addEventListener(type, event => {
            event.stopPropagation();
            if (type !== "contextmenu") event.preventDefault();
            if (type === "click" && video) {
                const target = video;
                hide();
                target.requestPictureInPicture().catch(() => {});
            }
        });
    }
})();
