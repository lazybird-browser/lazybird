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
│  │ toolbar, page)       │           │  (WebView::Application)  │ │
│  │                      │ ◄──────── │ Zedbird::View per tab    │ │
│  └──────────────────────┘ events,   │  (HeadlessWebView)       │ │
│                           frames    └────────────┬─────────────┘ │
└──────────────────────────────────────────────────┼───────────────┘
                                                   │ IPC
                     ladybird-render, ladybird-gpu, ladybird-net, … (Ladybird's helper processes)
```

- **`third_party/ladybird`** is Ladybird as a git submodule, unchanged.
- **`bridge/`** is C++ against Ladybird's `LibWebView`. `Engine` subclasses `WebView::Application`,
  the browser that Ladybird's Hub process runs. Each tab is a `View`, a `HeadlessWebView` whose
  pages present their frames from CPU memory. `zedbird_bridge.h` is the C interface to it.
  The bridge builds as part of Ladybird's own CMake build (see `bridge/inject.cmake`), so it
  compiles with the same flags as Ladybird's libraries.
- **`crates/ladybird_sys`** is the Rust declaration of that C interface, and links the bridge.
- **`crates/zedbird`** is the GPUI app. It runs the engine on a dedicated thread, paints each tab's
  newest frame, and sends the engine the page's size and input.

The engine runs inside Zedbird's own process, in place of the Hub that Ladybird's Qt UI talks to.
It starts Ladybird's helper processes from the `Ladybird.app` that the Ladybird build makes.

## Building

You need Xcode 26 or newer, and Ladybird's build tools:

```sh
brew install autoconf autoconf-archive automake ccache cmake libtool make nasm ninja pkg-config
```

Then build Ladybird and the bridge, and run Zedbird:

```sh
git submodule update --init
script/build-ladybird   # The first build takes an hour or more, and needs about 50 GB of disk.
cargo run               # Or: cargo run -- https://ladybird.org
```

After the first build, `cargo build` rebuilds the bridge whenever `bridge/` changes.

Notes:

- `script/build-ladybird` stops with the `brew install` line if a build tool is missing, and installs
  the Rust toolchain that Ladybird pins (it differs from Zedbird's).
- `RUST_LOG=zedbird=debug` logs every event the engine reports.

- `script/build-ladybird --preset Debug` builds Ladybird for debugging, in `Build/debug`. Point
  Cargo at it with `ZEDBIRD_LADYBIRD_BUILD_DIR=third_party/ladybird/Build/debug`.
- The toolchain is pinned in `rust-toolchain.toml`. Zed's terminal sets `RUSTUP_TOOLCHAIN`, which
  overrides the pin, so run `env -u RUSTUP_TOOLCHAIN cargo run` from there.
- The profile is in `~/Library/Application Support/Zedbird/Profile`, apart from Ladybird's own.
  `ZEDBIRD_PROFILE_DIR` moves it.
- `ZEDBIRD_LADYBIRD_ARGS` passes options to the engine, as in `ZEDBIRD_LADYBIRD_ARGS=--devtools`.

## Keys

| Key          | Action                   |
| ------------ | ------------------------ |
| ⌘T / ⌘W      | New tab / close tab      |
| ⌘L           | Focus the location bar   |
| ⌘R / ⌘.      | Reload / stop            |
| ⌘[ / ⌘]      | Back / forward           |
| ⌘= / ⌘- / ⌘0 | Zoom in / out / reset    |
| ⌃Tab / ⌃⇧Tab | Next / previous tab      |
| ⌥⌘S          | Show or hide the sidebar |

## What's missing

- **Zero-copy frames.** Each frame is copied out of the Compositor's IOSurface into a GPUI image.
  GPUI's `paint_surface` only takes NV12 `CVPixelBuffer`s so far. A BGRA path there would let the
  page's IOSurface go straight to the GPU.
- **Page dialogs and pickers.** `alert()`, `confirm()` and `prompt()` are dismissed at once.
  `<select>` dropdowns, file pickers, color and date pickers, permission prompts and context menus
  don't show yet.
- **Input methods.** Keys reach the page as typed text, without marked text, so IME composition
  doesn't work yet.
- **The location bar** only edits at its end.
- **Tabs and history** are not kept between runs, and there are no bookmarks or downloads UI.
