// Finds what the find bar asks for in the page, which the engine's own find cannot: matches of a regular expression or
// of whole words, and where every match is down the page, for the marks on the scrollbar. Zedbird runs it as the page's
// console would, with __OPTIONS__ replaced by the options as JSON, and reads back the JSON it returns:
// { count, index, markers } or { error }.
//
// The matches are kept on the window between runs, so that "next" and "previous" move through the same ones. Only
// matches within one text node are found.
(() => {
    const options = __OPTIONS__;
    const MAX_MATCHES = 2000;
    const state = (window.__zedbirdFind ??= { ranges: [], index: 0 });

    const clearHighlights = () => {
        if (window.CSS?.highlights) {
            CSS.highlights.delete("zedbird-find");
            CSS.highlights.delete("zedbird-find-current");
        }
        document.getElementById("zedbird-find-style")?.remove();
    };

    if (options.action === "end") {
        if (options.select) {
            clearHighlights();
            getSelection()?.removeAllRanges();
        }
        state.ranges = [];
        state.index = 0;
        return "";
    }

    if (options.action === "search") {
        state.ranges = [];
        state.index = 0;
        clearHighlights();
        let pattern;
        try {
            const source = options.regex ? options.query : options.query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
            pattern = new RegExp(options.word ? `\\b(?:${source})\\b` : source, options.caseSensitive ? "gu" : "giu");
        } catch (error) {
            return JSON.stringify({ error: String(error?.message ?? error) });
        }
        const root = document.body ?? document.documentElement;
        if (options.query.length > 0 && root) {
            const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
                acceptNode(node) {
                    const parent = node.parentElement;
                    if (!parent || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|TEXTAREA)$/.test(parent.tagName))
                        return NodeFilter.FILTER_REJECT;
                    return NodeFilter.FILTER_ACCEPT;
                },
            });
            for (let node; (node = walker.nextNode()) && state.ranges.length < MAX_MATCHES; ) {
                pattern.lastIndex = 0;
                for (let match; (match = pattern.exec(node.data)) && state.ranges.length < MAX_MATCHES; ) {
                    if (match[0].length === 0) {
                        pattern.lastIndex++;
                        continue;
                    }
                    const range = document.createRange();
                    range.setStart(node, match.index);
                    range.setEnd(node, match.index + match[0].length);
                    // Only text that shows is found.
                    const rect = range.getBoundingClientRect();
                    if (rect.width === 0 && rect.height === 0) continue;
                    state.ranges.push(range);
                }
            }
        }
    } else if (state.ranges.length > 0) {
        const step = options.action === "previous" ? -1 : 1;
        state.index = (state.index + step + state.ranges.length) % state.ranges.length;
    }

    const height = Math.max(document.documentElement.scrollHeight, 1);
    const markers = state.ranges.map(range => (range.getBoundingClientRect().top + scrollY) / height);

    if (options.select && state.ranges.length > 0) {
        const current = state.ranges[state.index];
        // The page shows every match, and the current one apart, where it can highlight text; otherwise it selects the
        // current one.
        if (window.CSS?.highlights && window.Highlight) {
            if (!document.getElementById("zedbird-find-style")) {
                const style = document.createElement("style");
                style.id = "zedbird-find-style";
                style.textContent =
                    "::highlight(zedbird-find) { background-color: rgba(255, 213, 0, 0.45); }" +
                    "::highlight(zedbird-find-current) { background-color: rgb(255, 150, 50); color: black; }";
                (document.head ?? document.documentElement).appendChild(style);
            }
            CSS.highlights.set("zedbird-find", new Highlight(...state.ranges));
            CSS.highlights.set("zedbird-find-current", new Highlight(current));
        } else {
            const selection = getSelection();
            selection?.removeAllRanges();
            selection?.addRange(current);
        }
        const rect = current.getBoundingClientRect();
        if (rect.top < 0 || rect.bottom > innerHeight)
            scrollTo({ top: rect.top + scrollY - innerHeight / 3, left: scrollX });
    }

    return JSON.stringify({ count: state.ranges.length, index: state.index, markers });
})()
