# Zedbird

A web browser with a [GPUI](https://github.com/zed-industries/gpui) shell around the
[Ladybird](https://ladybird.org) engine. The tabs are in a sidebar, with a toolbar across the top
and the macOS menu bar above it.

This is a proof of concept. It runs on macOS only.

## How it works

```
┌──────────────────────── zedbird process ────────────────────────┐
│  main thread: GPUI                  "ladybird" thread            │
│  ┌──────────────────────┐ commands  ┌──────────────────────────┐ │
│  │ Browser (sidebar,    │ ────────► │ Zedbird::Engine          │ │
│  │ toolbar)             │           │  (WebView::Application)  │ │
│  │ ┌──────────────────┐ │ ◄──────── │ Zedbird::View per tab    │ │
│  │ │ page: NSView +   │ │  events   │  (HeadlessWebView)       │ │
│  │ │ CALayerHost      │ │           └────────────┬─────────────┘ │
│  │ └────────▲─────────┘ │                        │               │
│  └──────────┼───────────┘                        │               │
└─────────────┼────────────────────────────────────┼───────────────┘
              │ CoreAnimation context              │ IPC
              │ (through the window server)        │
              └──────────── ladybird-gpu (Compositor), ladybird-render, ladybird-net, …
```

- **`third_party/ladybird`** is Ladybird as a git submodule, unchanged.
- **`bridge/`** is C++ against Ladybird's `LibWebView`. `Engine` subclasses `WebView::Application`,
  the browser that Ladybird's Hub process runs. Each tab is a `View`, a `HeadlessWebView`. The
  engine has one `WebView::PageHost`, which shows the active tab in a remote layer of Ladybird's
  Compositor. `zedbird_bridge.h` is the C interface to it.
  The bridge builds as part of Ladybird's own CMake build (see `bridge/inject.cmake`), so it
  compiles with the same flags as Ladybird's libraries.
- **`crates/ladybird_sys`** is the Rust declaration of that C interface, and links the bridge.
- **`crates/zedbird`** is the GPUI app. It runs the engine on a dedicated thread, and shows the page
  in a GPUI `NativeView` (`page_view.rs`): an `NSView` whose layer holds a `CALayerHost` for the
  Compositor's CoreAnimation context. The Compositor commits the page's frames into that context,
  so they go to the screen through the window server, and never pass through Zedbird. The view
  sends mouse input and key releases to the engine itself. It leaves key presses to GPUI, so key
  bindings work over the page as they do everywhere else, and the page area sends GPUI's key
  presses on to the engine.

  Where there is no remote layer, or with `ZEDBIRD_COPY_FRAMES=1`, the page's frames are copied
  out of CPU memory and painted as GPUI images instead (`page.rs`).

- **`third_party/gpui-component`** is [GPUI Component](https://github.com/longbridge/gpui-kit)
  1.0.0, Longbridge's component library, which the location bar's text input comes from. It is
  built against GPUI's crates.io release; `[patch.crates-io]` in `Cargo.toml` points that release
  at the GPUI commit Zedbird pins, so there is one GPUI in the build. The copy has the few changes
  that GPUI's main branch needs, each marked `ZEDBIRD:`.

The engine runs inside Zedbird's own process, in place of the Hub that Ladybird's Qt UI talks to.
It starts Ladybird's helper processes from the `Ladybird.app` that the Ladybird build makes.

## Building

You need Xcode 26 or newer, [mise](https://mise.jdx.dev), and the Ladybird build tools that mise
has no builds of:

```sh
brew install autoconf autoconf-archive automake ccache libtool make nasm pkg-config
```

mise installs the rest (Rust, Python, CMake, Ninja) from `mise.toml`. Then build Ladybird and the
bridge, and run Zedbird:

```sh
git submodule update --init
mise install
mise run ladybird   # The first build takes an hour or more, and needs about 50 GB of disk.
mise run run        # Or: mise run run https://ladybird.org
```

After the first build, `cargo build` rebuilds the bridge whenever `bridge/` changes. `mise tasks`
lists the other tasks:

| Task        | What it does                                                            |
| ----------- | ----------------------------------------------------------------------- |
| `ladybird`  | Builds Ladybird and the bridge (`script/build-ladybird`)                |
| `build`     | Builds Zedbird                                                          |
| `run`       | Runs Zedbird, with any URLs to open                                     |
| `run:debug` | Runs Zedbird, logging every event the engine reports                    |
| `run:copy`  | Runs Zedbird, painting copies of the frames instead of the remote layer |
| `fmt`       | Formats the Rust and the bridge's C++                                   |
| `lint`      | Checks formatting and runs Clippy                                       |

Notes:

- `script/build-ladybird` stops with the `brew install` line if a build tool is missing, and installs
  the Rust toolchain that Ladybird pins (it differs from Zedbird's).
- mise sets `RUSTUP_TOOLCHAIN` to Zedbird's toolchain in this directory, over any Rust that a global
  mise config pins. Without mise, run Cargo with `RUSTUP_TOOLCHAIN=1.100.0`.
- `mise run ladybird --preset Debug` builds Ladybird for debugging, in `Build/debug`. Point Cargo at
  it with `ZEDBIRD_LADYBIRD_BUILD_DIR=third_party/ladybird/Build/debug`.
- The profile is in `~/Library/Application Support/Zedbird/Profile`, apart from Ladybird's own.
  `ZEDBIRD_PROFILE_DIR` moves it.
- `ZEDBIRD_LADYBIRD_ARGS` passes options to the engine, as in `ZEDBIRD_LADYBIRD_ARGS=--devtools`.

## Keys

| Key          | Action                                    |
| ------------ | ----------------------------------------- |
| ⌘T / ⌘W      | New tab / close tab                       |
| ⌘L           | Focus the location bar                    |
| ⌘R / ⌘.      | Reload / stop                             |
| ⌘[ / ⌘]      | Back / forward                            |
| ⌘= / ⌘- / ⌘0 | Zoom in / out / reset                     |
| ⌃Tab / ⌃⇧Tab | Next / previous tab                       |
| ⌥⌘S          | Expand or collapse the sidebar            |
| ⌘D           | Bookmark the page, or remove its bookmark |
| ⇧⌘B          | Show or hide the bookmarks bar            |

## Tabs and bookmarks

- **Sidebar.** Collapsed, the sidebar is a rail of the tabs' icons. Rest the pointer on it and the
  full list expands over the page until the pointer leaves.
- **Tab groups.** Drag a tab onto another to put the two in a group, or onto a group's header to add
  it to that group. Drag a tab below the list to take it out of its group. Click a group's header
  to collapse it, and its `⋯` button to name it, color it, ungroup it, close it, or open a tab in
  it. Tabs that a page opens join the group of the page's tab.
- **Bookmarks** are kept in `zedbird-bookmarks.tsv` in the profile directory. Click one to open it,
  or ⌘-click or middle-click to open it in a new tab.

## Page menus

What a page asks the browser to show over it is drawn in GPUI, with gpui-component's popup menu
(`browser/page_popups.rs`), over the page's native view.

- **Context menus.** Right-click or Control-click. Links: open in a new tab (behind the current
  one), copy, download, save as. Images: open, copy the image or its address, save as. Video and
  audio: play, mute, controls, loop, picture in picture, full screen. Text: copy and search; in
  fields, cut, paste and select all; and spelling guesses. Elsewhere: back, forward and reload.
- **`<select>` dropdowns and `<datalist>` suggestions** open under their element. A dropdown takes
  the keyboard and starts on the chosen option; suggestions leave it to the text field.
- **Save As** asks where with the system's save panel. A notice at the bottom of the page reports
  each finished or failed download, with a button that shows the file in the Finder.

## What's missing

- **Synchronized resizing.** The page can lag a frame behind the window while the window resizes.
  The view shows white where the page hasn't caught up. Ladybird's Qt UI holds its window's
  commits for the page's frame (`PageHost::begin_synchronized_resize`), and Zedbird doesn't yet.

- **Page dialogs and pickers.** `alert()`, `confirm()` and `prompt()` are dismissed at once.
  File pickers, color and date pickers and permission prompts don't show yet.
- **Context menu extras.** Ladybird's "Inspect Element", "View Source", "Copy Link to Highlight",
  playback speed and extension items aren't offered yet. `data:` URLs can't be saved, as in
  Ladybird's own UI.
- **Input methods in the page.** Keys reach the page as typed text, without marked text, so IME
  composition and dead keys don't work in the page yet. The page view would have to implement
  `NSTextInputClient`. The location bar takes them.
- **Group names** are edited in Zedbird's own simple field (`text_field.rs`), which only edits at
  its end, rather than in the location bar's input.
- **Gestures.** Pinch to zoom, swipe to go back, and momentum phases of scrolling aren't sent
  to the page.

- **Tabs, groups and history** are not kept between runs, and there is no downloads list beyond
  the notice that a download finished.
- **Reordering.** Tabs can only move by being dropped on a tab or a group, and bookmarks can't be
  reordered or renamed.
