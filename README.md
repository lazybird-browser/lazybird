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
| ⌘Y           | Show the history                          |
| ⌘,           | Open the settings                         |
| ⌘K ⌘T        | Pick a theme                              |

## Tabs and bookmarks

- **Sidebar.** Drag its right edge to resize it, and double-click the edge for the default width.
  Collapsed, the sidebar is a rail of the tabs' icons. Rest the pointer on it and the full list
  slides out over the page until the pointer leaves. The width, and whether it is collapsed, are
  kept in `zedbird-ui.json` in the profile directory.
- **Tab groups.** Drag a tab onto another to put the two in a group, or onto a group's header to add
  it to that group. Drag a tab below the list to take it out of its group. Click a group's header
  to collapse it, and its `⋯` button to name it, color it, ungroup it, close it, or open a tab in
  it. Tabs that a page opens join the group of the page's tab.
- **Bookmarks** are kept in `zedbird-bookmarks.tsv` in the profile directory. Click one to open it,
  or ⌘-click or middle-click to open it in a new tab. Right-click one to open it, copy its link,
  edit its name or URL, or delete it. The bookmarks bar shows always, only on the new tab page,
  only while the pointer is over the toolbar, or never, as Bookmarks > Show Bookmarks Bar or the
  Appearance settings say, and hides while there are no bookmarks.

## Location bar and history

- The location bar hides `https://` until it is focused, and warns of pages served over plain HTTP.
  The star in it bookmarks the page.
- As you type, it lists Ladybird's suggestions: pages from the history, the browser's own pages, and
  the search engine's suggestions when they are on in the settings (Search). ↑ and ↓ move through
  them, Enter loads one, Escape closes the list.
- Ladybird leaves keeping the history to its UI, so the bridge keeps it as Ladybird's Qt UI does,
  in the profile's History database. `about:history` lists, searches and removes it.

## Appearance and themes

- Pages follow the system's light or dark appearance, and so do the browser's own pages.
- The chrome follows the Appearance section of `about:settings`: the interface theme (System,
  Light or Dark), the accent color, which tints the chrome as Ladybird's own UI does, and the
  websites' color scheme, which pages get.
- Zedbird also reads Zed's themes: those in `~/.config/zed/themes`, and those that Zed's
  extensions installed. Zedbird > Theme… (⌘K ⌘T, as in Zed) picks one for the current appearance,
  showing each as you move through the list.
- The new tab page is drawn in GPUI: a gradient in the theme's accent with a glow that follows the
  pointer, the time, and the sites you visit most.

## What pages show over themselves

Everything a page asks the browser to show is drawn in GPUI over the page's native view.

- **Context menus.** Right-click or Control-click. Links: open in a new tab (behind the current
  one), copy, download, save as. Images: open, copy the image or its address, save as. Video and
  audio: play, mute, controls, loop, picture in picture, full screen. Text: copy and search; in
  fields, cut, paste and select all; and spelling guesses. Elsewhere: back, forward and reload.
- **`<select>` dropdowns and `<datalist>` suggestions** open under their element. A dropdown takes
  the keyboard and starts on the chosen option; typing selects the option that starts with what
  you typed. Suggestions leave the keyboard to the text field.
- **`alert()`, `confirm()`, `prompt()`** and the question of whether to leave a page show as dialogs
  over their tab.
- **Pickers.** Date, month, week and datetime-local inputs open a calendar, and time inputs take a
  typed time (9:30, 14:05, 2:05 pm). Color inputs open swatches and a hex field. File inputs open
  the system's open panel.
- **Save As** asks where with the system's save panel. A notice at the bottom of the page reports
  each finished or failed download, with a button that shows the file in the Finder.

## Extensions

Ladybird runs WebExtensions. `about:extensions` (Zedbird > Extensions) installs, enables and removes
them; installing asks for the `.xpi` or `.zip`, and Zedbird shows Ladybird's install and permission
prompts. Unsigned extensions need "Allow unsigned extensions" in the Advanced settings, as in
Ladybird. Zedbird owns its profile as Ladybird does: a second Zedbird started with the same profile
hands its URLs to the first and quits.

## What's missing

- **Synchronized resizing.** The page can lag a frame behind the window while the window resizes.
  The view shows white where the page hasn't caught up. Ladybird's Qt UI holds its window's
  commits for the page's frame (`PageHost::begin_synchronized_resize`), and Zedbird doesn't yet.
- **Extension buttons and popups.** Extensions' toolbar buttons and their popups don't show yet.
- **Permission prompts** (camera, location, notifications) aren't shown yet.
- **File types.** GPUI's open panel can't filter by type, so a file input offers every file.
- **Context menu extras.** Ladybird's "Inspect Element", "View Source", "Copy Link to Highlight",
  playback speed and extension items aren't offered yet. `data:` URLs can't be saved, as in
  Ladybird's own UI.
- **Input methods in the page.** Keys reach the page as typed text, without marked text, so IME
  composition and dead keys don't work in the page yet. The page view would have to implement
  `NSTextInputClient`. The location bar takes them.
- **Gestures.** Pinch to zoom, swipe to go back, and momentum phases of scrolling aren't sent
  to the page.
- **More windows.** There is one window, so bookmarks have no "Open in New Window" yet.
- **Tabs and groups** are not kept between runs, and there is no downloads list beyond the notice
  that a download finished.
- **Reordering.** Tabs can only move by being dropped on a tab or a group, and bookmarks can't be
  reordered.
