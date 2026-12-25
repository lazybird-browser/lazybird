// The engine's own find cannot match regular expressions or whole words. It also does not report where the matches are
// down the page, for the marks on the scrollbar. So the find bar runs this script in the page, as the page's console
// would. Lazybird replaces __OPTIONS__ with the options as JSON. The script returns JSON: { count, index, markers } or
// { error }.
//
// The script keeps the matches on the window between runs. So "next" and "previous" move through the same matches. A
// match can cross the text of several elements, for example a link in a sentence. A match cannot cross from one block
// to the next. The script also searches the frames of the page's own origin, because the page can reach them.
(() => {
  const options = __OPTIONS__;
  const MAX_MATCHES = 2000;
  const state = (window.__lazybirdFind ??= { matches: [], index: 0 });

  // Returns the page's document and the documents of the frames that it can reach, in the order that they show.
  const documents = () => {
    const found = [];
    const visit = (doc) => {
      found.push(doc);
      for (const frame of doc.querySelectorAll("iframe, frame")) {
        let inner = null;
        try {
          inner = frame.contentDocument;
        } catch {
          // The frame is of another origin.
        }
        if (inner?.documentElement) visit(inner);
      }
    };
    visit(document);
    return found;
  };

  const clearHighlights = () => {
    for (const doc of documents()) {
      const highlights = doc.defaultView?.CSS?.highlights;
      if (highlights) {
        highlights.delete("lazybird-find");
        highlights.delete("lazybird-find-current");
      }
      doc.getElementById("lazybird-find-style")?.remove();
    }
  };

  // Returns the position of a document's viewport in the page's viewport. For a frame, this is where the frame shows
  // its document.
  const viewportOffset = (doc) => {
    let x = 0;
    let y = 0;
    for (
      let view = doc.defaultView;
      view && view !== window;
      view = view.parent
    ) {
      const frame = view.frameElement;
      if (!frame) break;
      const rect = frame.getBoundingClientRect();
      x += rect.left + frame.clientLeft;
      y += rect.top + frame.clientTop;
    }
    return { x, y };
  };

  if (options.action === "end") {
    if (options.select) {
      clearHighlights();
      for (const doc of documents()) doc.getSelection()?.removeAllRanges();
    }
    state.matches = [];
    state.index = 0;
    return "";
  }

  const search = (doc, pattern) => {
    const root = doc.body ?? doc.documentElement;
    const view = doc.defaultView;
    if (!root || !view) return;

    const blocks = new Map();
    const blockOf = (element) => {
      const path = [];
      let block = null;
      for (let current = element; current; current = current.parentElement) {
        if (blocks.has(current)) {
          block = blocks.get(current);
          break;
        }
        path.push(current);
        const display = view.getComputedStyle(current).display;
        if (!display.startsWith("inline") && display !== "contents") {
          block = current;
          break;
        }
      }
      for (const element of path) blocks.set(element, block ?? root);
      return block ?? root;
    };

    let text = "";
    const segments = [];
    let lastBlock = null;
    const walker = doc.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        const parent = node.parentElement;
        if (
          !parent ||
          /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|TEXTAREA)$/.test(parent.tagName)
        )
          return NodeFilter.FILTER_REJECT;
        return node.data.length > 0
          ? NodeFilter.FILTER_ACCEPT
          : NodeFilter.FILTER_SKIP;
      },
    });
    for (let node; (node = walker.nextNode());) {
      const block = blockOf(node.parentElement);
      // A match must not cross from one block into the next.
      if (lastBlock !== null && block !== lastBlock) text += "\n";
      lastBlock = block;
      segments.push({ node, start: text.length, block });
      text += node.data;
    }

    // Returns null when no text node holds the position, for example at the newline between two blocks.
    const segmentAt = (position) => {
      let low = 0;
      let high = segments.length - 1;
      while (low <= high) {
        const middle = (low + high) >> 1;
        const segment = segments[middle];
        if (position < segment.start) high = middle - 1;
        else if (position >= segment.start + segment.node.data.length)
          low = middle + 1;
        else return segment;
      }
      return null;
    };

    pattern.lastIndex = 0;
    for (
      let match;
      (match = pattern.exec(text)) && state.matches.length < MAX_MATCHES;
    ) {
      if (match[0].length === 0) {
        pattern.lastIndex++;
        continue;
      }
      const end = match.index + match[0].length;
      const first = segmentAt(match.index);
      const last = segmentAt(end - 1);
      if (!first || !last || first.block !== last.block) continue;
      const range = doc.createRange();
      range.setStart(first.node, match.index - first.start);
      range.setEnd(last.node, end - last.start);
      // A range with an empty rectangle does not show. The find does not count text that does not show.
      const rect = range.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) continue;
      state.matches.push({ doc, range });
    }
  };

  if (options.action === "search") {
    state.matches = [];
    state.index = 0;
    clearHighlights();
    let pattern;
    try {
      const source = options.regex
        ? options.query
        : options.query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      pattern = new RegExp(
        options.word ? `\\b(?:${source})\\b` : source,
        options.caseSensitive ? "gu" : "giu",
      );
    } catch (error) {
      return JSON.stringify({ error: String(error?.message ?? error) });
    }
    if (options.query.length > 0) {
      for (const doc of documents()) {
        if (state.matches.length >= MAX_MATCHES) break;
        search(doc, pattern);
      }
    }
  } else if (state.matches.length > 0) {
    const step = options.action === "previous" ? -1 : 1;
    state.index =
      (state.index + step + state.matches.length) % state.matches.length;
  }

  // For a match in a frame, the marker is where the frame shows the match on the page.
  const height = Math.max(document.documentElement.scrollHeight, 1);
  const markers = state.matches.map(({ doc, range }) => {
    const offset = viewportOffset(doc);
    return (range.getBoundingClientRect().top + offset.y + scrollY) / height;
  });

  if (options.select && state.matches.length > 0) {
    const current = state.matches[state.index];
    // When the page supports the CSS Custom Highlight API, the script highlights every match and shows the current
    // match in a different color. Otherwise, the script selects the current match.
    for (const doc of new Set(state.matches.map((match) => match.doc))) {
      const view = doc.defaultView;
      const ranges = state.matches
        .filter((match) => match.doc === doc)
        .map((match) => match.range);
      if (view?.CSS?.highlights && view.Highlight) {
        if (!doc.getElementById("lazybird-find-style")) {
          const style = doc.createElement("style");
          style.id = "lazybird-find-style";
          style.textContent =
            "::highlight(lazybird-find) { background-color: rgba(255, 213, 0, 0.45); }" +
            "::highlight(lazybird-find-current) { background-color: rgb(255, 150, 50); color: black; }";
          (doc.head ?? doc.documentElement).appendChild(style);
        }
        view.CSS.highlights.set("lazybird-find", new view.Highlight(...ranges));
        if (doc === current.doc)
          view.CSS.highlights.set(
            "lazybird-find-current",
            new view.Highlight(current.range),
          );
        else view.CSS.highlights.delete("lazybird-find-current");
      } else if (doc === current.doc) {
        const selection = doc.getSelection();
        selection?.removeAllRanges();
        selection?.addRange(current.range);
      }
    }

    const frameView = current.doc.defaultView;
    if (frameView && frameView !== window) {
      const rect = current.range.getBoundingClientRect();
      if (rect.top < 0 || rect.bottom > frameView.innerHeight)
        frameView.scrollTo({
          top: rect.top + frameView.scrollY - frameView.innerHeight / 3,
          left: frameView.scrollX,
        });
    }
    const rect = current.range.getBoundingClientRect();
    const top = rect.top + viewportOffset(current.doc).y;
    if (top < 0 || top + rect.height > innerHeight)
      scrollTo({ top: top + scrollY - innerHeight / 3, left: scrollX });
  }

  return JSON.stringify({
    count: state.matches.length,
    index: state.index,
    markers,
  });
})();
