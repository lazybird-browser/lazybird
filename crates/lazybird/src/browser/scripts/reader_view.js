// Replaces the page with the article that Readability finds in it, as Firefox's reader view does. The shell gives back
// the page by reloading it.
//
// The styles go in adoptedStyleSheets: a page's Content Security Policy blocks a <style> element that a script adds, but
// not a constructed style sheet.
(Readability, options) => {
  const state = Symbol.for("lazybird.readerView");
  if (window[state]) return JSON.stringify({ ok: true });

  const article = new Readability(document.cloneNode(true)).parse();
  if (!article || !article.content) return JSON.stringify({ ok: false });

  // The page's timers would go on changing a document that is no longer there, or put the page back.
  const lastTimer = setTimeout(() => {}, 0);
  for (let id = 0; id <= lastTimer; id++) {
    clearTimeout(id);
    clearInterval(id);
  }
  const lastFrame = requestAnimationFrame(() => {});
  for (let id = 0; id <= lastFrame; id++) cancelAnimationFrame(id);

  // DOMParser makes an inert document: nothing in it runs or loads until it moves into the page.
  const parsed = new DOMParser().parseFromString(article.content, "text/html");
  for (const element of parsed.querySelectorAll("script, style, link, meta, noscript, form, input, button")) {
    element.remove();
  }
  for (const element of parsed.querySelectorAll("*")) {
    for (const attribute of [...element.attributes]) {
      const name = attribute.name.toLowerCase();
      if (name.startsWith("on") || name === "style") element.removeAttribute(attribute.name);
      else if ((name === "href" || name === "src") && /^\s*javascript:/i.test(attribute.value))
        element.removeAttribute(attribute.name);
    }
  }

  const make = (tag, className, text) => {
    const element = document.createElement(tag);
    if (className) element.className = className;
    if (text) element.textContent = text;
    return element;
  };

  const html = document.createElement("html");
  html.lang = article.lang || document.documentElement.lang || "";
  if (article.dir) html.dir = article.dir;

  const head = make("head");
  const viewport = make("meta");
  viewport.name = "viewport";
  viewport.content = "width=device-width, initial-scale=1";
  head.append(viewport, make("title", null, article.title || document.title));

  const main = make("main");
  const header = make("header");
  if (article.siteName) header.append(make("div", "site", article.siteName));
  header.append(make("h1", null, article.title || document.title));
  const minutes = Math.max(1, Math.ceil((article.length || 0) / 1100));
  const details = [article.byline, `${minutes} min read`].filter(Boolean).join(" · ");
  header.append(make("div", "details", details));

  const content = make("article");
  for (const node of [...parsed.body.childNodes]) content.append(document.importNode(node, true));
  main.append(header, content);

  const FONT_SIZES = [14, 16, 18, 20, 22, 24, 27, 30, 34];
  const WIDTHS = [520, 600, 680, 760, 860, 980];
  const LINE_HEIGHTS = [1.35, 1.5, 1.6, 1.75, 1.9, 2.1];
  const DEFAULTS = { fontSize: 3, width: 2, lineHeight: 2, serif: true, justify: false };
  const layout = { ...DEFAULTS };

  const icon = (paths) =>
    `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" ` +
    `stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths}</svg>`;
  const ICONS = {
    theme: icon(
      '<path d="M12 22a10 10 0 1 1 10-10c0 2.8-2.2 4-4 4h-2a2 2 0 0 0-1.5 3.3A2 2 0 0 1 12 22Z"/>' +
        '<circle cx="7.5" cy="10.5" r="1"/><circle cx="12" cy="7" r="1"/><circle cx="16.5" cy="10.5" r="1"/>',
    ),
    close: icon('<path d="M18 6 6 18M6 6l12 12"/>'),
    minus: icon('<path d="M5 12h14"/>'),
    plus: icon('<path d="M5 12h14M12 5v14"/>'),
    width: icon('<path d="M3 5v14M21 5v14M7 12h10M10 9l-3 3 3 3M14 9l3 3-3 3"/>'),
    lineHeight: icon('<path d="M3 6h18M3 18h18M12 9v6M9.5 11 12 8.5 14.5 11M9.5 13 12 15.5 14.5 13"/>'),
    alignLeft: icon('<path d="M4 6h16M4 10h10M4 14h16M4 18h10"/>'),
    justify: icon('<path d="M4 6h16M4 10h16M4 14h16M4 18h16"/>'),
  };

  const button = (className, title, content) => {
    const element = make("button", className);
    element.type = "button";
    element.title = title;
    element.setAttribute("aria-label", title);
    element.innerHTML = content;
    return element;
  };

  // A row of buttons of which one is on, such as the fonts.
  const segmented = (choices, isOn, choose) => {
    const row = make("div", "segmented");
    const buttons = choices.map(({ title, content }, index) => {
      const choice = button(null, title, content);
      choice.addEventListener("click", () => choose(index));
      row.append(choice);
      return choice;
    });
    return { row, refresh: () => buttons.forEach((choice, index) => choice.classList.toggle("on", isOn(index))) };
  };

  // `event` is "input" to apply each step as the slider moves, or "change" to apply the value once the user lets go.
  const slider = (title, iconName, steps, key, event) => {
    const row = make("div", "slider");
    row.append(make("span", "slider-icon"));
    row.firstChild.innerHTML = ICONS[iconName];
    const input = make("input");
    input.type = "range";
    input.min = "0";
    input.max = String(steps.length - 1);
    input.step = "1";
    input.title = title;
    input.setAttribute("aria-label", title);
    input.addEventListener(event, () => {
      layout[key] = Number(input.value);
      applyLayout();
    });
    row.append(input);
    return { row, refresh: () => (input.value = String(layout[key])) };
  };

  const panel = make("div", "panel");
  panel.hidden = true;
  const section = (title) => panel.append(make("div", "panel-title", title));
  const field = (label, control) => {
    const row = make("div", "field");
    row.append(make("span", "field-label", label), control);
    panel.append(row);
  };

  section("Text");
  const sizeButtons = make("div", "steppers");
  const smaller = button(null, "Smaller Text", ICONS.minus);
  const larger = button(null, "Larger Text", ICONS.plus);
  smaller.addEventListener("click", () => {
    layout.fontSize = Math.max(0, layout.fontSize - 1);
    applyLayout();
  });
  larger.addEventListener("click", () => {
    layout.fontSize = Math.min(FONT_SIZES.length - 1, layout.fontSize + 1);
    applyLayout();
  });
  sizeButtons.append(smaller, larger);
  field("Text size", sizeButtons);
  const fonts = segmented(
    [
      { title: "Serif", content: '<span class="serif">Serif</span>' },
      { title: "Sans-serif", content: "Sans-serif" },
    ],
    (index) => (index === 0) === layout.serif,
    (index) => {
      layout.serif = index === 0;
      applyLayout();
    },
  );
  panel.append(fonts.row);

  panel.append(make("div", "separator"));
  section("Layout");
  panel.append(make("span", "field-label", "Content width"));
  // The toolbar sits beside the article, so a new width moves the slider out from under the pointer.
  const width = slider("Content Width", "width", WIDTHS, "width", "change");
  panel.append(width.row);
  panel.append(make("span", "field-label", "Line spacing"));
  const lineHeight = slider("Line Spacing", "lineHeight", LINE_HEIGHTS, "lineHeight", "input");
  panel.append(lineHeight.row);
  panel.append(make("span", "field-label", "Text alignment"));
  const alignment = segmented(
    [
      { title: "Align Left", content: ICONS.alignLeft },
      { title: "Justify", content: ICONS.justify },
    ],
    (index) => (index === 1) === layout.justify,
    (index) => {
      layout.justify = index === 1;
      applyLayout();
    },
  );
  panel.append(alignment.row);

  const reset = make("button", "reset", "Reset to defaults");
  reset.type = "button";
  reset.addEventListener("click", () => {
    Object.assign(layout, DEFAULTS);
    applyLayout();
  });
  panel.append(reset);

  const applyLayout = () => {
    html.style.setProperty("--font-size", `${FONT_SIZES[layout.fontSize]}px`);
    html.style.setProperty("--width", `${WIDTHS[layout.width]}px`);
    html.style.setProperty("--line-height", String(LINE_HEIGHTS[layout.lineHeight]));
    html.style.setProperty("--text-align", layout.justify ? "justify" : "start");
    html.style.setProperty(
      "--font",
      layout.serif ? 'Charter, "Iowan Old Style", Georgia, serif' : "system-ui, -apple-system, sans-serif",
    );
    smaller.disabled = layout.fontSize === 0;
    larger.disabled = layout.fontSize === FONT_SIZES.length - 1;
    for (const control of [fonts, width, lineHeight, alignment]) control.refresh();
  };

  // "browser" follows the window's theme, which the shell sends with setColors.
  const THEMES = [
    { id: "browser", label: "Browser" },
    {
      id: "light",
      label: "Light",
      colors: {
        background: "#fbfbf9",
        surface: "#f1f1ee",
        text: "#1b1b1b",
        muted: "#5e5e5e",
        accent: "#0b5fcc",
        border: "#dadad5",
        hover: "#e6e6e2",
        selection: "rgb(11 95 204 / 0.22)",
        "color-scheme": "light",
      },
    },
    {
      id: "sepia",
      label: "Sepia",
      colors: {
        background: "#f4ecd8",
        surface: "#ebe0c7",
        text: "#3d3022",
        muted: "#6f5d46",
        accent: "#9a531c",
        border: "#d9cba9",
        hover: "#e2d5b6",
        selection: "rgb(154 83 28 / 0.22)",
        "color-scheme": "light",
      },
    },
    {
      id: "dark",
      label: "Dark",
      colors: {
        background: "#2a2a2d",
        surface: "#353539",
        text: "#ececec",
        muted: "#a9a9ae",
        accent: "#7ab7ff",
        border: "#46464b",
        hover: "#404045",
        selection: "rgb(122 183 255 / 0.3)",
        "color-scheme": "dark",
      },
    },
    {
      id: "contrast",
      label: "Contrast",
      colors: {
        background: "#000000",
        surface: "#141414",
        text: "#ffffff",
        muted: "#d6d6d6",
        accent: "#ffd60a",
        border: "#6a6a6a",
        hover: "#2b2b2b",
        selection: "rgb(255 214 10 / 0.35)",
        "color-scheme": "dark",
      },
    },
  ];
  let browserColors = options.colors;
  let themeId = "browser";
  const applyColors = () => {
    const colors = THEMES.find((theme) => theme.id === themeId).colors || browserColors;
    for (const [name, value] of Object.entries(colors)) html.style.setProperty(`--${name}`, value);
    themeChoices.refresh();
  };

  const themePanel = make("div", "panel");
  themePanel.hidden = true;
  themePanel.append(make("div", "panel-title", "Theme"));
  const themeGrid = make("div", "themes");
  const themeButtons = THEMES.map((theme) => {
    const choice = button("theme-choice", `${theme.label} Theme`, "");
    const swatch = make("span", "swatch");
    choice.append(swatch, make("span", null, theme.label));
    choice.addEventListener("click", () => {
      themeId = theme.id;
      applyColors();
    });
    themeGrid.append(choice);
    return { choice, swatch, theme };
  });
  themePanel.append(themeGrid);
  const themeChoices = {
    refresh: () => {
      for (const { choice, swatch, theme } of themeButtons) {
        choice.classList.toggle("on", theme.id === themeId);
        const colors = theme.colors || browserColors;
        swatch.style.background = colors.background;
        swatch.style.color = colors.text;
      }
    },
  };

  // Reloading gives back the page. The shell sees the page load, and takes reader view as closed.
  const toolbar = make("nav", "toolbar");
  toolbar.setAttribute("aria-label", "Reader View");
  const close = button("tool", "Close Reader View", ICONS.close);
  close.addEventListener("click", () => location.reload());
  const panels = [
    { tool: button("tool", "Text and Layout", '<span class="aa">Aa</span>'), panel },
    { tool: button("tool", "Theme", ICONS.theme), panel: themePanel },
  ];
  const showPanel = (shown) => {
    for (const { tool, panel } of panels) {
      const isShown = panel === shown;
      panel.hidden = !isShown;
      tool.classList.toggle("on", isShown);
      tool.setAttribute("aria-expanded", String(isShown));
      // The tooltip would cover the panel.
      tool.title = isShown ? "" : tool.getAttribute("aria-label");
    }
  };
  for (const { tool, panel } of panels) {
    tool.addEventListener("click", (event) => {
      event.stopPropagation();
      showPanel(panel.hidden ? panel : null);
    });
    panel.addEventListener("click", (event) => event.stopPropagation());
  }
  document.addEventListener("click", () => showPanel(null));
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") showPanel(null);
  });
  toolbar.append(close, ...panels.map(({ tool }) => tool), panel, themePanel);

  const body = make("body");
  body.append(toolbar, main);
  html.append(head, body);

  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    html {
      background: var(--background);
      color: var(--text);
      color-scheme: var(--color-scheme);
    }
    body {
      margin: 0;
      font-family: var(--font);
      font-size: var(--font-size);
      line-height: var(--line-height);
      overflow-wrap: break-word;
    }
    main {
      box-sizing: content-box;
      max-width: var(--width);
      margin: 0 auto;
      padding: 72px 28px 120px;
      /* Room for the toolbar when the window is too narrow to have it beside the article. */
      padding-left: max(28px, calc(76px - (100vw - var(--width) - 56px) / 2));
    }
    header {
      margin-bottom: 1.8em;
      padding-bottom: 1.2em;
      border-bottom: 1px solid var(--border);
    }
    .site {
      color: var(--muted);
      font-family: system-ui, -apple-system, sans-serif;
      font-size: 0.7em;
      font-weight: 600;
      letter-spacing: 0.06em;
      text-transform: uppercase;
    }
    h1 {
      margin: 0.3em 0;
      font-size: 1.9em;
      line-height: 1.2;
    }
    .details {
      color: var(--muted);
      font-family: system-ui, -apple-system, sans-serif;
      font-size: 0.75em;
    }
    article p, article li { text-align: var(--text-align); }
    article h2, article h3, article h4 { line-height: 1.3; margin: 1.6em 0 0.6em; }
    article img, article video, article svg, article iframe { max-width: 100%; height: auto; }
    article figure { margin: 1.5em 0; }
    article figcaption { color: var(--muted); font-size: 0.8em; margin-top: 0.4em; }
    article a { color: var(--accent); }
    article blockquote {
      margin: 1.2em 0;
      padding-left: 1em;
      border-left: 3px solid var(--border);
      color: var(--muted);
    }
    article pre, article code {
      font-family: ui-monospace, "SF Mono", Menlo, monospace;
      font-size: 0.85em;
    }
    article code { padding: 0.1em 0.3em; border-radius: 4px; background: var(--surface); }
    article pre { padding: 1em; overflow: auto; border-radius: 8px; background: var(--surface); }
    article pre code { padding: 0; background: none; font-size: 1em; }
    article table { border-collapse: collapse; margin: 1.2em 0; font-size: 0.9em; }
    article th, article td { padding: 0.3em 0.6em; border: 1px solid var(--border); }
    article hr { border: none; border-top: 1px solid var(--border); }
    ::selection { background: var(--selection); }
    .toolbar {
      position: fixed;
      top: 72px;
      /* Beside the article, or at the window's edge when the window is too narrow for that. */
      left: max(12px, calc(50% - var(--width) / 2 - 64px));
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 6px;
      border: 1px solid var(--border);
      border-radius: 12px;
      font: 13px system-ui, -apple-system, sans-serif;
      color: var(--muted);
    }
    .toolbar button {
      all: unset;
      box-sizing: border-box;
      display: flex;
      align-items: center;
      justify-content: center;
      cursor: pointer;
    }
    .toolbar button:disabled { opacity: 0.4; cursor: default; }
    .toolbar .tool {
      width: 32px;
      height: 32px;
      border-radius: 8px;
    }
    .toolbar .tool:hover { background: var(--hover); color: var(--text); }
    .toolbar .tool.on { background: var(--hover); color: var(--accent); }
    .aa { font-size: 14px; font-weight: 500; }
    .panel {
      position: absolute;
      top: 0;
      left: calc(100% + 8px);
      width: 300px;
      box-sizing: border-box;
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 14px 16px 12px;
      border: 1px solid var(--border);
      border-radius: 12px;
      background: var(--surface);
      color: var(--text);
      box-shadow: 0 12px 32px rgb(0 0 0 / 0.25);
    }
    .panel[hidden] { display: none; }
    .themes { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
    .toolbar .theme-choice {
      justify-content: flex-start;
      gap: 10px;
      height: 40px;
      padding: 0 12px;
      border: 1px solid var(--border);
      border-radius: 8px;
    }
    .toolbar .theme-choice:hover { background: var(--hover); }
    .toolbar .theme-choice.on { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
    .swatch {
      display: flex;
      align-items: center;
      justify-content: center;
      width: 20px;
      height: 20px;
      border-radius: 50%;
      border: 1px solid var(--border);
      font: 600 10px Charter, Georgia, serif;
    }
    .swatch::after { content: "A"; }
    .panel-title { font-size: 14px; font-weight: 600; margin-bottom: 2px; }
    .field { display: flex; align-items: center; justify-content: space-between; }
    .field-label { color: var(--muted); font-size: 12px; }
    .separator { height: 1px; margin: 6px 0; background: var(--border); }
    .steppers { display: flex; gap: 6px; }
    .steppers button {
      width: 30px;
      height: 28px;
      border-radius: 7px;
      background: var(--hover);
    }
    .steppers button:not(:disabled):hover { color: var(--accent); }
    .segmented {
      display: flex;
      padding: 2px;
      gap: 2px;
      border-radius: 8px;
      background: var(--background);
    }
    .segmented button {
      flex: 1;
      height: 28px;
      border-radius: 6px;
      color: var(--muted);
    }
    .segmented button:hover { color: var(--text); }
    .segmented button.on { background: var(--hover); color: var(--accent); }
    .serif { font-family: Charter, "Iowan Old Style", Georgia, serif; font-size: 14px; }
    .slider { display: flex; align-items: center; gap: 10px; color: var(--muted); }
    .slider-icon { display: flex; }
    .slider input { flex: 1; margin: 0; accent-color: var(--accent); }
    .toolbar .reset {
      align-self: flex-end;
      margin-top: 4px;
      color: var(--accent);
      font-size: 12px;
    }
    .toolbar .reset:hover { text-decoration: underline; }
  `);

  const setColors = (colors) => {
    browserColors = colors;
    applyColors();
  };
  applyColors();
  applyLayout();

  document.replaceChild(html, document.documentElement);
  document.adoptedStyleSheets = [sheet];
  window.scrollTo(0, 0);
  window[state] = { setColors };
  return JSON.stringify({ ok: true });
};
