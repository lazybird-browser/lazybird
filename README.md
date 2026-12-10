# Zadybird

A web browser with a [GPUI](https://github.com/zed-industries/gpui) shell around the
[Ladybird](https://ladybird.org) engine. The tabs are in a sidebar or along the top, as the
settings say, with a toolbar across the top and the macOS menu bar above it.

This is a proof of concept. It runs on macOS only.

## How it works

```
┌──────────────────────── zadybird process ────────────────────────┐
│  main thread: GPUI                  "ladybird" thread            │
│  ┌──────────────────────┐ commands  ┌──────────────────────────┐ │
│  │ Browser (sidebar,    │ ────────► │ Zadybird::Engine          │ │
│  │ toolbar)             │           │  (WebView::Application)  │ │
│  │ ┌──────────────────┐ │ ◄──────── │ Zadybird::View per tab    │ │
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
  engine has up to three `WebView::PageHost`s, each with a remote layer of Ladybird's Compositor:
  one shows the active tab, one the second pane of a split, and one the popup of an extension's
  toolbar button. `zadybird_bridge.h` is the C interface to it.
  The bridge builds as part of Ladybird's own CMake build (see `bridge/inject.cmake`), so it
  compiles with the same flags as Ladybird's libraries.
- **`crates/ladybird_sys`** is the Rust declaration of that C interface, and links the bridge.
- **`crates/zadybird`** is the GPUI app. It runs the engine on a dedicated thread, and shows the page
  in a GPUI `NativeView` (`page_view.rs`): an `NSView` whose layer holds a `CALayerHost` for the
  Compositor's CoreAnimation context. The Compositor commits the page's frames into that context,
  so they go to the screen through the window server, and never pass through Zadybird. The view
  sends mouse input and key releases to the engine itself. It leaves key presses to GPUI, so key
  bindings work over the page as they do everywhere else, and the page area sends GPUI's key
  presses on to the engine.

  Where there is no remote layer, or with `ZADYBIRD_COPY_FRAMES=1`, the page's frames are copied
  out of CPU memory and painted as GPUI images instead (`page.rs`).

- **`third_party/gpui-component`** is [GPUI Component](https://github.com/longbridge/gpui-kit)
  1.0.0, Longbridge's component library, which the location bar's text input comes from. It is
  built against GPUI's crates.io release; `[patch.crates-io]` in `Cargo.toml` points that release
  at the GPUI commit Zadybird pins, so there is one GPUI in the build. The copy has the few changes
  that GPUI's main branch needs, each marked `ZADYBIRD:`.

The engine runs inside Zadybird's own process, in place of the Hub that Ladybird's Qt UI talks to.
It starts Ladybird's helper processes from the `Ladybird.app` that the Ladybird build makes.

## Building

You need Xcode 26 or newer, [mise](https://mise.jdx.dev), and the Ladybird build tools that mise
has no builds of:

```sh
brew install autoconf autoconf-archive automake ccache libtool make nasm pkg-config
```

mise installs the rest (Rust, Python, CMake, Ninja) from `mise.toml`. Then build Ladybird and the
bridge, and run Zadybird:

```sh
git submodule update --init
mise install
mise run ladybird   # The first build takes an hour or more, and needs about 50 GB of disk.
mise run dev        # Or: mise run dev https://ladybird.org
```

After the first build, `cargo build` rebuilds the bridge whenever `bridge/` changes. `mise tasks`
lists the other tasks:

| Task        | What it does                                                             |
| ----------- | ------------------------------------------------------------------------ |
| `ladybird`  | Builds Ladybird and the bridge (`script/build-ladybird`)                 |
| `build`     | Builds Zadybird                                                          |
| `dev`       | Runs Zadybird, with any URLs to open                                     |
| `dev:debug` | Runs Zadybird, logging every event the engine reports                    |
| `dev:copy`  | Runs Zadybird, painting copies of the frames instead of the remote layer |
| `fmt`       | Formats the Rust and the bridge's C++                                    |
| `lint`      | Checks formatting and runs Clippy                                        |

Notes:

- `script/build-ladybird` stops with the `brew install` line if a build tool is missing, and installs
  the Rust toolchain that Ladybird pins (it differs from Zadybird's).
- mise sets `RUSTUP_TOOLCHAIN` to Zadybird's toolchain in this directory, over any Rust that a global
  mise config pins. Without mise, run Cargo with `RUSTUP_TOOLCHAIN=1.100.0`.
- `mise run ladybird --preset Debug` builds Ladybird for debugging, in `Build/debug`. Point Cargo at
  it with `ZADYBIRD_LADYBIRD_BUILD_DIR=third_party/ladybird/Build/debug`.
- The profile is in `~/Library/Application Support/Zadybird/Profile`, apart from Ladybird's own.
  `ZADYBIRD_PROFILE_DIR` moves it. Zadybird was called Zedbird, and moves a profile it finds in
  `Application Support/Zedbird` here the first time it starts.
- `ZADYBIRD_LADYBIRD_ARGS` passes options to the engine, as in `ZADYBIRD_LADYBIRD_ARGS=--devtools`.

## Keys

| Key          | Action                                    |
| ------------ | ----------------------------------------- |
| ⌘T / ⌘W      | New tab / close tab                       |
| ⌘N           | New window                                |
| ⇧⌘P          | New private window                        |
| ⇧⌘T          | Reopen the last closed tab or window      |
| ⌘1 … ⌘8 / ⌘9 | Show that tab / the last tab              |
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
| ⌘F           | Find in the page                          |
| ⌘G / ⇧⌘G     | Next / previous match                     |
| ⌘\\          | Open or close a split view                |
| ⇧⌘J          | Show the downloads                        |

## Tabs and bookmarks

- **Where the tabs are** follows the Tabs section of `about:settings`: along the top, in a sidebar
  on the left or the right, or in a sidebar that also holds the toolbar while it is open.
- **Everything in the sidebar.** With the toolbar in the open sidebar, its bottom row has buttons
  that collapse the sidebar and list the bookmarks, which have no bar there, and the extensions'
  buttons, with the downloads' while a download started since you last opened the downloads.
- **Sidebar.** Drag its inner edge to resize it, and double-click the edge for the default width.
  Collapsed, the sidebar is a rail of the tabs' icons. With "Expand on hover" in the settings,
  resting the pointer on it slides the full list out over the page until the pointer leaves. The
  settings keep the width, and whether it is collapsed.
- **Tab strip.** Tabs along the top get at least the width the settings say. Drag a tab onto
  another to move it there, or onto a group's label to add it to the group. Click a label to
  collapse its group, and right-click it to name it, color it or close it.
- **A tab's menu** (right-click) reloads, duplicates or pins the tab, opens it in a split view,
  adds it to a new group or takes it out of one, moves it to a new window or another one, copies
  its link, and closes it, the others, or those below it. In the sidebar, dropping a tab on the
  top or bottom of another puts it before or after that one.
- **Pinned tabs** come first and show only their icons. They only close once unpinned.
- **Windows.** ⌘N opens another window, with tabs of its own. Closing a window's last tab closes the
  window, unless it is the only one.
- **Private windows** (⇧⌘P) are violet, as Ladybird's are, and their tabs are in Ladybird's private
  session: they keep no history, share no cookies or storage with the other windows, and leave
  nothing to the session or to ⇧⌘T. The session ends when the last private window closes, which
  discards its cookies, its storage, its downloads and its sites' zoom levels. A tab that a page
  opens stays in a window as private as the page's. Extensions don't run in private windows, so
  their buttons are hidden there.
- **The browser's menu** (the button at the end of the toolbar) opens a new window or a private
  one, the downloads, the extensions, find in page and the settings, and zooms the page: − and +
  change the zoom, and the percentage resets it.
- **Sessions.** Zadybird keeps its windows, tabs and groups in `zadybird-session.json` in the profile
  directory, and opens them again when it starts if "Restore previous session" is on in the
  settings, which Zadybird turns on once. Otherwise only the pinned tabs come back. Restored tabs
  load when they are first shown. ⇧⌘T reopens the tabs and windows you closed, the last first.
- **Previews.** Rest the pointer on a tab to see a picture of its page, as the Compositor last
  showed it.
- **Split view** shows two tabs side by side, each in a native view with a remote layer of its own.
  Click into a pane to make its tab the active one; drag the divider to resize the panes. Drop a
  dragged tab on the right half of the page to open it beside the active one.
- **Tab groups.** Drag a tab onto another to put the two in a group, or onto a group's header to add
  it to that group. Drag a tab below the list to take it out of its group. Click a group's header
  to collapse it, and its `⋯` button to name it, color it, ungroup it, close it, or open a tab in
  it. Tabs that a page opens join the group of the page's tab.
- **Bookmarks** are kept in `zadybird-bookmarks.json` in the profile directory. Click one to open it,
  or ⌘-click or middle-click to open it in a new tab. Right-click one to open it, copy its link,
  edit its name or URL, move it into a folder, or delete it. Folders open as menus, with their
  folders as submenus, and open in a new tab or a new window. Drag a bookmark onto a folder to put it there, or onto another bookmark to
  put it before that one. Right-click the bar to add a bookmark or a folder, or to say when the bar
  shows: always, only on the new tab page, only while the pointer is over the toolbar, or never.
  It hides while there are no bookmarks.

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
- Zadybird also reads Zed's themes: those in `~/.config/zed/themes`, and those that Zed's
  extensions installed. Zadybird > Theme… (⌘K ⌘T, as in Zed) picks one for the current appearance,
  showing each as you move through the list.
- The new tab page is drawn in GPUI: a gradient in the theme's accent with a glow that follows the
  pointer, the time, and the sites you visit most, which its settings button can hide.

## Find, downloads and gestures

- **Find in page** (⌘F) has toggles for matching case, whole words and regular expressions, and
  marks beside the scrollbar where the matches are. Plain text is found by the engine. Whole words
  and regular expressions are found by a script in the page, which highlights them with the CSS
  Custom Highlight API. It finds matches across the elements of a block, as across a link in a
  sentence, and in the page's frames of its own origin.
- **Downloads** are listed in a window of their own (⇧⌘J, or the toolbar's download button, which
  shows their progress), where they pause, resume, cancel, retry, and show their files.
- **Swiping** two fingers left or right on the touchpad goes back or forward, where the page cannot
  scroll that way, as in Ladybird's own macOS frontend.
- **Resizing** the window resizes the page with it: the window's commit waits up to a frame for the
  page's frame at the new size, as Ladybird's own macOS window does, so no white shows at its edges.
- **Input methods** compose text in the page's fields, as for Japanese or Chinese, and dead keys
  type their accents.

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
- **Permission prompts.** A site that asks for the camera, the microphone, the location or
  notifications gets a card at the top of the page, worded as Ladybird's own, with the devices to
  choose from where there are several.
- **Pickers.** Date, month, week and datetime-local inputs open a calendar, and time inputs take a
  typed time (9:30, 14:05, 2:05 pm). Color inputs open swatches and a hex field. File inputs open
  the system's open panel, which offers only the files the input accepts.
- **Save As** asks where with the system's save panel. A notice at the bottom of the page reports
  each finished or failed download, with a button that shows the file in the Finder.

## Extensions

Ladybird runs WebExtensions. `about:extensions` (Zadybird > Extensions) installs, enables and removes
them; installing asks for the `.xpi` or `.zip`, and Zadybird shows Ladybird's install and permission
prompts. Unsigned extensions need "Allow unsigned extensions" in the Advanced settings, as in
Ladybird. Zadybird owns its profile as Ladybird does: a second Zadybird started with the same profile
hands its URLs to the first and quits.

Extensions' toolbar buttons show in the toolbar, with their badges, and the extensions button (the
puzzle piece) lists every one and pins it to the toolbar or unpins it. A button opens its
extension's popup under it, in a native view that shows the popup's page from a remote layer of
its own. Context menus, `<select>` dropdowns and dialogs of the popup's page show over the popup.

## What's missing

- **Context menu extras.** Ladybird's "Inspect Element", "View Source", "Copy Link to Highlight",
  playback speed and extension items aren't offered yet. `data:` URLs can't be saved, as in
  Ladybird's own UI.
- **Gestures.** Pinch to zoom isn't sent to the page.
- **Split view resizing** isn't synchronized with the window, as the main pane's is.
- **Extensions' buttons** in a window that isn't focused show what their extensions set for the
  focused window's tab.
- **Find** doesn't reach frames of other origins.
- **Closed tabs** open again at their last page, without their history.
