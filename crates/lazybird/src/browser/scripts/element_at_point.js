// The screenshot tool runs this script in the page to find the element under the pointer. Lazybird replaces __POINT__
// with the position as JSON, { x, y }. The script returns JSON, { left, top, right, bottom }, or null when there is no
// element. All of these are fractions of what the page shows, so that the zoom of the page does not matter.
(() => {
  const point = __POINT__;
  // A smaller element is hard to aim at, and seldom what the user wants. Its parent is taken instead.
  const MIN_SIDE = 16;

  const viewport = window.visualViewport;
  const shown = {
    left: viewport?.offsetLeft ?? 0,
    top: viewport?.offsetTop ?? 0,
    width: viewport?.width ?? innerWidth,
    height: viewport?.height ?? innerHeight,
  };
  const intersect = (a, b) => ({
    left: Math.max(a.left, b.left),
    top: Math.max(a.top, b.top),
    right: Math.min(a.right, b.right),
    bottom: Math.min(a.bottom, b.bottom),
  });

  let x = shown.left + point.x * shown.width;
  let y = shown.top + point.y * shown.height;
  // The visible area, and the origin of the document that is searched, both in the page's coordinates.
  let clip = {
    left: shown.left,
    top: shown.top,
    right: shown.left + shown.width,
    bottom: shown.top + shown.height,
  };
  let origin = { x: 0, y: 0 };

  let element = null;
  let root = document;
  while (root) {
    const found = root.elementFromPoint(x - origin.x, y - origin.y);
    // A shadow root answers with its host, or an element outside it, when none of its own elements is there.
    if (!found || found.getRootNode() !== root) break;
    element = found;
    root = found.shadowRoot;
    if (found.localName !== "iframe" && found.localName !== "frame") continue;
    let inner = null;
    try {
      inner = found.contentDocument;
    } catch {
      // The frame is of another origin.
    }
    if (!inner?.documentElement) break;
    const frame = found.getBoundingClientRect();
    const style = getComputedStyle(found);
    const left = origin.x + frame.left + found.clientLeft + (parseFloat(style.paddingLeft) || 0);
    const top = origin.y + frame.top + found.clientTop + (parseFloat(style.paddingTop) || 0);
    const content = {
      left,
      top,
      right: left + inner.defaultView.innerWidth,
      bottom: top + inner.defaultView.innerHeight,
    };
    // The pointer is on the frame's border.
    if (x < content.left || x >= content.right || y < content.top || y >= content.bottom) break;
    clip = intersect(clip, content);
    origin = { x: left, y: top };
    root = inner;
  }

  let best = null;
  for (let node = element; node; node = node.parentElement ?? node.getRootNode().host) {
    const rect = node.getBoundingClientRect();
    const visible = intersect(
      {
        left: rect.left + origin.x,
        top: rect.top + origin.y,
        right: rect.right + origin.x,
        bottom: rect.bottom + origin.y,
      },
      clip,
    );
    const width = visible.right - visible.left;
    const height = visible.bottom - visible.top;
    if (width <= 0 || height <= 0) continue;
    best = visible;
    if (width >= MIN_SIDE && height >= MIN_SIDE) break;
  }
  if (!best) return "null";
  return JSON.stringify({
    left: (best.left - shown.left) / shown.width,
    top: (best.top - shown.top) / shown.height,
    right: (best.right - shown.left) / shown.width,
    bottom: (best.bottom - shown.top) / shown.height,
  });
})()
