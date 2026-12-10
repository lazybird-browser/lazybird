// Finds what the find bar asks for in the page, which the engine's own find cannot: matches of a regular expression or
// of whole words, and where every match is down the page, for the marks on the scrollbar. Zanybird runs it as the page's
// console would, with __OPTIONS__ replaced by the options as JSON, and reads back the JSON it returns:
// { count, index, markers } or { error }.
//
// The matches are kept on the window between runs, so that "next" and "previous" move through the same ones. A match
// may run across the text of several elements, as across a link in a sentence, but not from one block to the next. The
// frames of the page that it can reach, those of its own origin, are searched too.
(() => {
  const options = __OPTIONS__;
  const MAX_MATCHES = 2000;
  const state = (window.__zanybirdFind ??= { matches: [], index: 0 });

  // The page's document and those of the frames in it that it can reach, in the order they show.
  const documents = () => {
    const found = [];
    const visit = (doc) => {
      found.push(doc);
      for (const frame of doc.querySelectorAll("iframe, frame")) {
        let inner = null;
        try {
          inner = frame.contentDocument;
        } catch {
          // A frame of another origin.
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
        highlights.delete("zanybird-find");
        highlights.delete("zanybird-find-current");
      }
      doc.getElementById("zanybird-find-style")?.remove();
    }
  };

  // Where a document's viewport is in the page's, which is where a frame shows it.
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

  // Finds the matches in one document: its text runs together within each block, and stops at the block's end.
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
      // A match does not run from one block into the next.
      if (lastBlock !== null && block !== lastBlock) text += "\n";
      lastBlock = block;
      segments.push({ node, start: text.length, block });
      text += node.data;
    }

    // The segment that holds the text at this place, if a text node does.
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
      // Only text that shows is found.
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

  // Where each match is down the page, which a match in a frame is where the frame shows it.
  const height = Math.max(document.documentElement.scrollHeight, 1);
  const markers = state.matches.map(({ doc, range }) => {
    const offset = viewportOffset(doc);
    return (range.getBoundingClientRect().top + offset.y + scrollY) / height;
  });

  if (options.select && state.matches.length > 0) {
    const current = state.matches[state.index];
    // The page shows every match, and the current one apart, where it can highlight text; otherwise it selects the
    // current one.
    for (const doc of new Set(state.matches.map((match) => match.doc))) {
      const view = doc.defaultView;
      const ranges = state.matches
        .filter((match) => match.doc === doc)
        .map((match) => match.range);
      if (view?.CSS?.highlights && view.Highlight) {
        if (!doc.getElementById("zanybird-find-style")) {
          const style = doc.createElement("style");
          style.id = "zanybird-find-style";
          style.textContent =
            "::highlight(zanybird-find) { background-color: rgba(255, 213, 0, 0.45); }" +
            "::highlight(zanybird-find-current) { background-color: rgb(255, 150, 50); color: black; }";
          (doc.head ?? doc.documentElement).appendChild(style);
        }
        view.CSS.highlights.set("zanybird-find", new view.Highlight(...ranges));
        if (doc === current.doc)
          view.CSS.highlights.set(
            "zanybird-find-current",
            new view.Highlight(current.range),
          );
        else view.CSS.highlights.delete("zanybird-find-current");
      } else if (doc === current.doc) {
        const selection = doc.getSelection();
        selection?.removeAllRanges();
        selection?.addRange(current.range);
      }
    }

    // The current match scrolls into its frame's view, and the frame into the page's.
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
