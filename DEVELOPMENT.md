# Developing Lazybird

How Lazybird is put together, how to build it, and how its parts work. [README.md](README.md) is for
people who use the browser. [AGENTS.md](AGENTS.md) has the rules for working in the code.

## How it works

```
┌──────────────────────── lazybird process ────────────────────────┐
│  main thread: GPUI                  "ladybird" thread            │
│  ┌──────────────────────┐ commands  ┌──────────────────────────┐ │
│  │ Browser (sidebar,    │ ────────► │ Lazybird::Engine         │ │
│  │ toolbar)             │           │  (WebView::Application)  │ │
│  │ ┌──────────────────┐ │ ◄──────── │ Lazybird::View per tab   │ │
│  │ │ page: NSView +   │ │  events   │  (HeadlessWebView)       │ │
│  │ │ CALayerHost      │ │           └────────────┬─────────────┘ │
│  │ └────────▲─────────┘ │                        │               │
│  └──────────┼───────────┘                        │               │
└─────────────┼────────────────────────────────────┼───────────────┘
              │ CoreAnimation context              │ IPC
              │ (through the window server)        │
              └──────────── ladybird-gpu (Compositor), ladybird-render, ladybird-net, …
```

The engine runs inside Lazybird's own process, in place of the Hub process that Ladybird's Qt UI
talks to. It starts Ladybird's helper processes from the `Ladybird.app` that the Ladybird build
makes.

- **`third_party/ladybird`** is Ladybird as a git submodule, unchanged.
- **`bridge/`** is C++ against Ladybird's `LibWebView`. `Engine` subclasses `WebView::Application`,
  the browser that Ladybird's Hub process runs. Each tab is a `View`, a `HeadlessWebView`. Each
  window has three `WebView::PageHost`s, each with a remote layer of Ladybird's Compositor: one shows
  the active tab, one the second pane of a split, and one the popup of an extension's toolbar
  button. `lazybird_bridge.h` is the C interface to it. The bridge builds as part of Ladybird's own
  CMake build (see `bridge/inject.cmake`), so it compiles with the same flags as Ladybird's
  libraries.
- **`crates/ladybird_sys`** is the hand-written Rust declaration of that C interface, and links the
  bridge.
- **`crates/lazybird`** is the GPUI app. It runs the engine on a thread of its own. On macOS, it
  shows the page in a GPUI `NativeView` (`page_view.rs`): an `NSView` whose layer holds a
  `CALayerHost` for the Compositor's CoreAnimation context. The Compositor commits the page's frames
  into that context, so they go to the screen through the window server, and never pass through
  Lazybird.

  On Linux, where there is no remote layer, and with `LAZYBIRD_COPY_FRAMES=1`, the page's frames are
  copied out of CPU memory and painted as GPUI images instead (`page.rs`). Each split pane and an
  extension's popup do the same. The macOS-only modules (`page_view.rs`, `resize_sync.rs`,
  `open_panel.rs`) have stand-ins on other systems with the same interface (`page_view_unavailable.rs`,
  `resize_sync_unavailable.rs`, `open_panel_gpui.rs`), which `main.rs` picks with `cfg_select!`.

- **`third_party/gpui-component`** is [GPUI Component](https://github.com/longbridge/gpui-kit)
  1.0.0, Longbridge's component library, which the text inputs and menus come from. It is built
  against GPUI's crates.io release; `[patch.crates-io]` in `Cargo.toml` points that release at the
  GPUI commit Lazybird pins, so there is one GPUI in the build. The copy has the few changes that
  Lazybird needs, each marked `LAZYBIRD:`.
  `.agents/skills/update-gpui/SKILL.md` says how to update GPUI and the copy.

## Building

You need [mise](https://mise.jdx.dev). It installs Rust, Python, CMake, Ninja and ccache from
`mise.toml`.

- **macOS:** you also need Xcode 26 or newer. mise installs Ladybird's other build tools (autoconf,
  autoconf-archive, automake, libtool, make, NASM, pkg-config) from conda-forge with its `conda:`
  backend.
- **Linux:** install the packages that Ladybird's
  [build instructions](third_party/ladybird/Documentation/BuildInstructionsLadybird.md) list for
  your distribution, which include Qt 6.10 or newer and those build tools, and GPUI's: on Fedora,
  `fontconfig-devel wayland-devel libxkbcommon-devel libxcb-devel libxkbcommon-x11-devel
  vulkan-loader`. The bridge also links GIO. Lazybird is tested on Fedora 45.

Then install the tools and run Lazybird:

```sh
mise install   # Also checks out the Ladybird submodule, the first time.
mise run dev   # Or: mise run dev https://ladybird.org
```

When Ladybird was never built, `build`, `dev`, `dev:debug`, `dev:copy`, `test` and `test:e2e` first
run `script/build-ladybird`, through the hidden task `ladybird:first`. That first build takes an hour
or more, and needs about 50 GB of disk. `ladybird:first` only checks that the bridge library exists,
and does nothing when `LAZYBIRD_LADYBIRD_BUILD_DIR` is set. Rebuild Ladybird itself, as after an
update, with `mise run ladybird`.

After the first build, `cargo build` rebuilds the bridge whenever `bridge/` changes: the build
script of `ladybird_sys` runs Ninja on the `lazybird_bridge` target. It skips Ninja while
`script/build-ladybird` holds `.lazybird-build.lock` in the build directory, since two Ninja runs in
one directory race; a second `script/build-ladybird` waits for the lock. `mise tasks` lists the tasks:

| Task        | What it does                                                             |
| ----------- | ------------------------------------------------------------------------ |
| `ladybird`  | Builds Ladybird and the bridge (`script/build-ladybird`)                 |
| `build`     | Builds Lazybird                                                          |
| `dev`       | Runs Lazybird, with any URLs to open                                     |
| `dev:debug` | Runs Lazybird, logging every event the engine reports                    |
| `dev:copy`  | Runs Lazybird, painting copies of the frames instead of the remote layer |
| `bundle`    | Makes `Lazybird.app`, with Ladybird inside, in `target/release` (macOS)  |
| `fmt`       | Formats the Rust and the bridge's C++                                    |
| `lint`      | Checks formatting and runs Clippy                                        |
| `test`      | Runs the unit tests and the UI tests                                     |
| `test:e2e`  | Runs the end-to-end tests, which show the real browser's windows         |
| `check`     | `lint` and `test`, as before a commit                                    |
| `test:linux`| Builds and tests for Linux in a Fedora container (`script/test-linux`)   |

`cargo test -p lazybird` runs the tests.

`mise run test:linux` checks the Linux build from any machine with Podman or Docker. It builds the
image in `script/linux/Containerfile` (Fedora 45, with Ladybird's and GPUI's packages, Xvfb and a
software Vulkan driver), copies the source into a volume, and runs `mise run ladybird`, `lint`,
`test` and `test:e2e` there under Xvfb. The volume keeps the build, so the first run takes an hour or
more and later runs rebuild only what changed. `script/test-linux --shell` opens a shell in the
container instead, `--skip-e2e` leaves out the end-to-end tests, and `--clean` removes the image and
the volume. A CI job would run the same container and tasks.

Notes:

- `script/build-ladybird` stops if a build tool is missing, and installs the Rust toolchain that
  Ladybird pins, which differs from Lazybird's. Run it through mise (`mise run ladybird`): on macOS,
  the `[env]` of `mise.toml` tells aclocal where the conda tools' macros are, and puts Apple's
  `libtool` before conda's GNU libtool, which Skia's build cannot use.
- GPUI has no display backend on Linux unless a feature names one, so `Cargo.toml` turns on its
  `x11` and `wayland` features.
- mise sets `RUSTUP_TOOLCHAIN` to Lazybird's toolchain in this directory, over any Rust that a global
  mise config pins. Without mise, run Cargo with `RUSTUP_TOOLCHAIN=1.100.0`.
- `mise run ladybird --preset Debug` builds Ladybird for debugging, in `Build/debug`.
- vcpkg hashes the CMake version into every dependency it builds, so changing the CMake version in
  `mise.toml` rebuilds all of Ladybird's dependencies.
- Ladybird is pinned to one commit of its `master` branch. `.agents/skills/update-ladybird/SKILL.md`
  says how to move the pin to a newer commit or a release, and what to check when the bridge
  stops building.

### Environment variables

| Variable                      | What it does                                                                      |
| ----------------------------- | --------------------------------------------------------------------------------- |
| `LAZYBIRD_PROFILE_DIR`        | Where the profile is, instead of `Lazybird/Profile` in the system's data folder   |
| `LAZYBIRD_COPY_FRAMES=1`      | Paints copies of the pages' frames instead of showing the remote layers           |
| `LAZYBIRD_LADYBIRD_ARGS`      | More options for the engine, as in `LAZYBIRD_LADYBIRD_ARGS=--devtools`            |
| `LAZYBIRD_LADYBIRD_BUILD_DIR` | The Ladybird build to link, as `third_party/ladybird/Build/debug`                 |
| `LAZYBIRD_SKIP_BRIDGE_BUILD`  | Leaves the bridge as it is, instead of having Ninja bring it up to date           |
| `LAZYBIRD_LADYBIRD_PRESET`    | The preset that `script/build-ladybird` builds by default                         |
| `RUST_LOG=lazybird=debug`     | Logs every event the engine reports                                               |
| `LAZYBIRD_AUTOMATION_SOCKET`  | A Unix socket that the end-to-end tests drive the browser through                 |

## The source

`crates/lazybird/src`:

| File                    | What it holds                                                         |
| ----------------------- | --------------------------------------------------------------------- |
| `main.rs`               | Startup, the key bindings and the menu bar                            |
| `engine.rs`             | Commands to the engine, and its callbacks as `EngineEvent`s           |
| `hub.rs`                | What the windows share, and the routing of the engine's events        |
| `browser.rs`            | A browser window: its tabs, toolbar and page area                     |
| `browser/*.rs`          | The parts of a window: sidebar, tab strip, menus, dialogs, find bar … |
| `page_view.rs`          | The native view that shows a page's remote layer                      |
| `page.rs`               | The page area that paints copies of the frames                        |
| `native_menu.rs`        | On macOS, the system's menus that open at the pointer                 |
| `about_panel.rs`        | On macOS, the system's About panel                                    |
| `resize_sync.rs`        | Resizing the page together with its window                            |
| `picture_in_picture.rs` | The floating window of a video in picture-in-picture                  |
| `floating_window.rs`    | On macOS, what makes that window float and keep its video's shape     |
| `location_bar.rs`       | The location bar and its suggestions                                  |
| `downloads.rs`          | The downloads, which each window's downloads panel shows              |
| `bookmarks.rs`          | The bookmarks                                                         |
| `session.rs`            | The session, which restores the windows and tabs                      |
| `ui_state.rs`           | What the interface remembers of itself, such as the chosen themes     |
| `theme.rs`              | The chrome's colors: Ladybird's color themes and Zed's themes         |
| `zed_themes.rs`         | Zed's theme extensions: the extension API, and the installed themes   |

## How the parts work

### The engine and its events

- The engine runs on its own thread, which `lb_engine_run()` starts. The shell's commands go to it
  through `run_on_engine` and `run_on_tab` in `lazybird_bridge.cpp`, which drop a command that
  comes before the engine runs. A window tells the engine of itself again once the engine is ready.
- Each of `Engine`'s commands is a `Command`, which `run()` in `engine.rs` turns into a call of the
  bridge, or which a test's engine records.
- The engine's callbacks (`LbCallbacks`) become `EngineEvent`s, which `Hub::dispatch` sends to the
  window they are for: a tab's events to the window that has the tab, a window's to that window, and
  the rest to the focused window or to every window.

### Windows

- The `Hub` is a GPUI global that owns the engine and what the windows share. Each window is a
  `Browser`, with an ID that the engine knows it by, and page hosts of its own.
- `browser/windows.rs` holds what a window opens with, moving tabs between windows, and the tabs and
  windows that the user closed. Tabs of a restored session wait for the engine until they are first
  shown.
- A private window's tabs are views in Ladybird's private browsing session. The engine opens the tabs
  that pages open in a window as private as the page, or has the shell open one for them. When the
  last private window closes, the engine resets the private session, which discards its downloads
  and its sites' zoom levels. Private windows are left out of the session and of the closed tabs.

### Showing pages

- `page_view.rs` sends the mouse input over the page to the engine itself, and the key releases,
  which GPUI never hears of. It leaves key presses to GPUI, so key bindings work over the page as
  anywhere else, and the page area sends GPUI's key presses on to the engine.
- Input methods compose text through GPUI's `EntityInputHandler` (`browser/text_input.rs`), which
  hands the page's focused field the marked and committed text.
- `resize_sync.rs` resizes the pages together with the window, as Ladybird's own macOS window does:
  the page host of each pane that resizes holds the Compositor's changes, and the window's
  CoreAnimation commit waits up to a frame for the panes' frames at the new size. Both panes of a
  split do this, so the divider moves with the pages.
- Where a page has no frame, as when it misses that frame while the window grows, the page area
  shows the page's canvas color, as Ladybird's macOS UI does. The engine reports it with every
  frame, and the bridge passes it on when it changes (`page_background_changed`). Until the first
  report, the area is Ladybird's dark or light canvas color, as the theme is dark or light. An
  extension's popup shows its page's color in the same way. The bridge sends that color again when
  the popup opens, because the shell drops what it hears of a popup before then. The engine takes a
  popup's page away before it says that the popup closed, so a click outside the popup hides it at
  once.
- Each window tells the engine its display's refresh rate, and on macOS its `CGDirectDisplayID`,
  whose display link the Compositor times the frames by (`lb_window_set_display`); it tells it again
  when the window moves. Ladybird sends that to the Compositor only when the UI sets it, which a page
  of a site that the tab goes to later never gets, and the Compositor then paces that page to 60
  frames a second. So `View::prepare_page_for_navigable` sends it to each new page.
- On macOS, the page view sets the page's cursor itself, as an `NSCursor`: the standard cursors, a
  transparent one for `cursor: none` and the page's own images, which the bridge sends through
  `image_cursor_changed`. GPUI has no hidden cursor and no cursor images, so the pages of copied
  frames show the arrow for those.
- Everything a page asks the browser to show, such as `<select>` options, dialogs, pickers and
  permission prompts, is drawn in GPUI over the page's native view.
- The menus that open at the pointer, such as a page's or a tab's context menu, are AppKit menus on
  macOS (`native_menu.rs`). GPUI draws the menus that open from a button, the menus with a slider,
  and every menu on Linux and under a test. AppKit tracks a menu in a loop of its own. GPUI's tasks
  are blocks of the main dispatch queue, which runs no other block while one runs, so the menu opens
  from a block of the main run loop, and GPUI keeps running while it is open. The menu takes the
  release of the button that opened it, so the page gets that release when the menu closes, as in
  Ladybird's Mac UI. The automation channel's `menu` request closes an AppKit menu and runs the
  item.
- Tooltips and form controls' validation messages are bubbles over the page
  (`browser/page_bubbles.rs`). Ladybird says only when the pointer enters an element with a title,
  so `View` adds where the pointer last was over the page, and the shell shows the tooltip there
  after a short delay.

### Features with details of their own

- **History.** Ladybird leaves keeping the history to its UI, so the bridge keeps it as Ladybird's Qt
  UI does, in the profile's `History.db` (`bridge/Places.cpp`), which also answers the location
  bar's suggestions.
- **Ladybird's pages that its UI answers.** `about:history` and `about:downloads` send their
  messages to the UI, as Ladybird's Qt UI answers them. `Places` gets them through
  `ApplicationWebUI` and sends those of a downloads page to a `DownloadsPage`
  (`bridge/DownloadsPage.cpp`). Opening a downloaded file goes to the shell
  (`open_downloaded_file`), as AppKit opens files on the main thread.
- **Completing in the location bar.** Ladybird marks a suggestion `can_be_inline_completed` for an
  address the user went to directly, which the history counts from the visits that `lb_tab_load`
  makes with `from_location_bar`, and for what the user went to before from the same typed text. The
  shell reports each use of the location bar with `lb_engine_record_location_bar_use()`, as
  Ladybird's `Omnibox` records its engagements, except in private windows. That is what completes a
  site after one visit, also when the site redirects to an address with a query. `location_bar.rs`
  completes the typed text to the first such suggestion, as Ladybird's `Omnibox` does, in a simpler
  form: it completes only at the end of the text, keeps the completion while the user types into it,
  and completes nothing after a key that deletes until the user types again. Suggestions carry their
  page's favicon.
- **Discarding tabs.** Ladybird's `TabDiscarder` asks a view's UI to discard a tab that stayed
  hidden for long, or for memory, and `unload_by_user()` asks for the tabs of one process.
  `View::did_request_discard()` asks Ladybird to keep the tab's state (its sessionStorage and mute
  state), keeps the tab's session history in the `Engine`, and closes the view. The shell gets
  `tab_discarded`, marks the tab unloaded, and creates it again with the same ID when it shows;
  `Engine::create_tab` then restores the history and the state. Ladybird discards only tabs whose
  history the view reports (`set_reports_session_history`), which the bridge turns on for tabs of
  normal windows, and never a pinned tab, which the shell tells it of (`lb_tab_set_pinned`). When
  the tab menu opens, `lb_tab_unload_check` waits up to 100 ms for the engine's
  `other_tabs_to_unload_by_user()`, which turns Unload Tab off or names the other tabs of the
  process, as Ladybird's Qt menu does.
- **Tab histories.** Each tab of a normal window has a random `history_key`, which the session
  keeps. The shell gives it to the engine (`lb_tab_set_history_key`) before it opens the tab. A
  second after the tab's history changes (`did_change_session_history`), and when the engine quits,
  `TabHistories` writes it to the profile's `lazybird-tab-histories` database, and `create_tab`
  restores it for a key that has one. When the shell starts, it tells the engine the keys of its
  session (`lb_engine_keep_tab_histories`), and the engine deletes the others. The tables, and the
  code that reads and writes them (`bridge/SessionHistorySnapshotStorage.cpp`), come from Ladybird's
  Qt UI, which keeps its sessions in the same way.
- **Closed tabs.** When the user closes a tab that ⇧⌘T can reopen, the shell closes it with
  `ClosedTabHistory::Keep`, and the `Engine` keeps the tab's session history under its ID. The
  `SessionTab` in the hub's list of closed tabs and windows carries that ID (`engine_tab`, not
  saved). A reopened tab gets a new ID: the old view may not have closed yet. So the shell first
  sends `lb_tab_restore_closed_history(old, new)`, and `Engine::create_tab` restores the history as
  for a discarded tab. The hub tells the engine to forget the history of a tab it drops from the
  list, and of the tabs of a window that it does not keep, such as the last window.
- **Find in page.** Plain text is found by the engine. Whole words and regular expressions are found
  by `browser/find_in_page.js`, a script in the page, which highlights the matches with the CSS
  Custom Highlight API. It finds matches across the elements of a block and in the page's frames of
  its own origin.
- **Reader view.** Ladybird has no reader mode, so Lazybird uses Mozilla's Readability, a copy of
  which is in `browser/readability`. When an `http` or `https` page finishes loading, the window
  evaluates `isProbablyReaderable` in it, and shows the location bar's reader view button if the
  answer is yes. Opening reader view evaluates `browser/reader_view.js`, which parses the article
  and replaces the document with it, colored with the window's theme. It stops the page's timers,
  and its styles go in `document.adoptedStyleSheets`, which a page's Content Security Policy does
  not block as it blocks a `<style>` element. Both scripts run with `lb_tab_evaluate`, which
  answers with the script's result. Closing reader view reloads the page (`reader_view.rs`).
- **Extensions.** `bridge/Extensions.cpp` sends each window the toolbar buttons of the extensions for
  its active tab. Extensions see the windows and their tabs as each browser window reports them
  (`Browser::report_window`, `lb_window_report`), which it does after each change that they see:
  the tabs and their order, the shown tab, the tab that the user moved, the focus and the frame. The
  engine gives Ladybird the report with the tabs' views, as `ExtensionTabs::window_did_report()`
  wants. A window reports that it closes before its tabs close, and again when a tab gets a page,
  since extensions see only the tabs with one. Without reports, Ladybird would make
  each tab a window of its own after a second. Extensions' requests to change the windows, such as
  `tabs.move()` and `windows.create()`, come as `EngineEvent::WindowRequest`, which
  `browser/extension_windows.rs` carries out as the user would, and the shell answers with
  `lb_window_request_done` after the windows that changed reported. A new window answers with its
  first report. Ladybird forgets a closed window only once its tabs' views are gone, so the engine
  holds the answer to `windows.remove()` until then. The shell knows a popup only once it is ready to show, so the popup's `View`
  holds a dialog until then. A popup is a view of its own in its window's popup page host, which a
  native view under its button shows. Ladybird decides when a popup is ready to show (loaded, with
  content, at a settled size), and only then does the shell hear of it; another click on the button
  before then cancels it.
- **Themes.** The hub keeps one `ThemeRegistry` for every window, read from `lazybird-themes` in the
  profile, never from Zed's own directories. The theme picker (`browser/theme_picker.rs`) is a
  popup in the window with two pages: the themes Lazybird has, and Zed's
  (`browser/theme_browser.rs`). That page asks Zed's extension API
  (`api.zed.dev/extensions?provides=themes`) through `ureq` on a background thread, downloads an
  extension's `.tar.gz` to read its `themes/*.json`, and installs an extension by writing those
  files to `lazybird-themes/<id>/`. It tells the window what to try or keep with
  `ThemeBrowserEvent`s, and the window shows a tried theme until the picker closes. An install
  reloads every window's themes itself, so it finishes even if the picker closed. Tests give the
  hub a `ThemeSource` of their own and a temporary themes directory.
- **Zoom.** `View` reports each tab's zoom level when it changes, for the browser's menu.
- **Links to other applications.** Ladybird leaves finding the application that opens a URL to its
  UI. `bridge/ExternalURLHandlerMacOS.mm` asks `NSWorkspace`, as Ladybird's macOS UI does, and
  hands the launch's answer back to the engine's thread. On Linux, `bridge/ExternalURLHandlerGIO.cpp`
  asks GIO for the scheme's default application, as Ladybird's Qt UI does. Ladybird decides when to ask the user
  (`external_url_confirmation`), which the shell does with a page dialog.
- **Clipboard reads.** A page's `navigator.clipboard.read()` waits for the user to press a Paste
  button (`paste_confirmation`), which stays disabled for a second, as in Ladybird's UI.
- **The clipboard.** On macOS, the bridge reads and writes `NSPasteboard` from the engine's thread
  (`bridge/ClipboardMacOS.mm`), with each of the item's text, HTML and PNG representations. Pasted
  RTF becomes HTML and text, and TIFF becomes PNG, since a page can't read either. On Linux, the
  clipboard belongs to the shell's connection to the display server, so the bridge asks the shell
  (`bridge/ClipboardShell.cpp`): `read_clipboard` asks for the text, which `lb_engine_clipboard_read`
  answers, and `write_clipboard` puts text or a PNG on it: GPUI's clipboard has no HTML. So the engine reads the clipboard only asynchronously,
  through `read_clipboard_text` and `read_clipboard_item`.
- **Keys.** The key bindings say `secondary`, which GPUI reads as ⌘ on macOS and Ctrl elsewhere
  (`main.rs`), and `platform_text.rs` names the key in the interface's text.
- **Developer tools.** View Source asks the view for its source (`lb_tab_view_source`), which
  Ladybird opens in a new tab through `open_blank_new_tab()`. Ladybird's developer tools are a
  server that speaks Firefox's remote debugging protocol, with Firefox as the client.
  `Engine::open_devtools()` starts the server and has Ladybird open Firefox for the focused tab.
  Ladybird looks for Firefox only in `/Applications/Firefox.app` and on the `PATH`, so `main()` adds
  Firefox Developer Edition and Nightly to the end of the `PATH` when there is no Firefox.app. A
  context menu offers Inspect Element while a client is connected (`can_inspect_element`).
- **Context menus.** `View::did_request_context_menu()` sends the shell what the menu is for, with
  the items that extensions add (`extension_items`), which `lb_tab_click_extension_menu_item()`
  clicks. For selected text, Ladybird makes the link to the highlight only after the menu opens
  (`did_make_link_to_highlight`); if the user picks Copy Link to Highlight before it arrives, the
  view copies it when it does.
- **Passkeys.** Ladybird runs WebAuthn ceremonies itself, with a macOS backend that keeps passkeys
  in the keychain, and asks its UI to show each step. `View` turns its passkey hooks into one
  `passkey_prompt` callback per step (a choice, a security key with an optional QR code, a PIN, or
  a message), each with an ID that `lb_tab_answer_passkey_prompt` answers. A new step answers an
  open one with nothing, as Ladybird's Qt UI does. `browser/passkey_prompt.rs` draws the steps on
  one card, and paints the QR code's modules itself.
- **Tab indicators.** `View` reports Ladybird's tab indicators (playing audio, using the location,
  the microphone or the camera) and the tab's mute state together, whenever either changes
  (`tab_indicators_changed`). It also checks in `did_change_state()`, as an extension can mute a
  tab without telling the view otherwise. `lb_tab_set_muted` mutes a tab.
- **Pinches.** The page view's `magnifyWithEvent:`, and GPUI's `PinchEvent` where the frames are
  copied, send each step of a touchpad pinch to the engine as a `Web::PinchEvent`
  (`lb_tab_pinch_event`). Ladybird dispatches a wheel event with Control held for it, which a page
  can cancel, and otherwise zooms the visual viewport in the Compositor. The first step of each
  pinch starts a new gesture.
- **Swipes.** A two-finger swipe that no scroller of the page takes goes back or forward
  (`browser/swipe.rs`), as in Ladybird's own macOS frontend. Where the trackpad settings swipe
  between pages with three fingers, AppKit sends the page view one `swipeWithEvent:` instead,
  which goes back or forward at once, as in Chromium.
- **Site settings.** `View` sends the settings of the page's site (`site_settings`) while the shell
  watches them (`lb_tab_watch_site_settings`): once when the panel opens, and again when Ladybird's
  settings, the page's site, or what content blocking blocked on it change. It reads them as
  Ladybird's Qt panel does, from `Settings` and the view's permission rows, and the `lb_tab_set_site_*`
  commands change them there. `browser/site_settings.rs` draws the panel.
- **Screenshots.** `lb_tab_take_screenshot` asks for a picture of what the page shows, which `View`
  takes from the Compositor's last frame (`take_frame_snapshot()`, as tab previews do), or of the
  whole page, which WebContent paints. `View` overrides `did_receive_screenshot()` to keep the whole
  page's picture rather than have Ladybird save it, and passes on the screenshots it didn't ask for.
  Either comes back as `screenshot`, with the ID it was asked for. `browser/screenshot.rs` shows the
  first as a still over the page, as Ladybird's Qt UI does, so that the user selects what they saw;
  crops the selection from it in device pixels; and encodes the PNG, for the clipboard or the
  downloads folder (`XDG_DOWNLOAD_DIR`, or `~/Downloads`, as Ladybird finds it), on a background
  thread.
- **The app bundle.** `script/bundle-macos` (`mise run bundle`) builds Lazybird for release and puts
  `Lazybird.app` together, with the bundle identifier `org.lazybird.Lazybird`:
  - `Contents/MacOS` has `lazybird` and Ladybird's helper processes, all but `ladybird` (its Qt UI)
    and `ladybird-hub` (whose place Lazybird's process takes). `engine.rs` finds the helpers next to
    the executable when they are there, and in the Ladybird build otherwise.
  - `Contents/lib` has the libraries that these link, found by following their `@rpath`s through the
    Ladybird build and vcpkg's libraries, so Qt and Sparkle stay out. The script rewrites the rpaths
    to point inside the bundle and strips the debug information.
  - `Contents/Resources` has Ladybird's resources, and the asset catalog that `actool` compiles from
    `icons/lazybird.icon`, with the dark and tinted icons.
  - `Info.plist` claims `http`, `https` and HTML files, so macOS offers Lazybird as a default
    browser. GPUI hands the app the URLs that macOS opens with it, and `Hub::open_urls` opens them.
  - The script signs ad hoc by default, which runs on the Mac that built it. Each helper keeps the
    entitlements of Ladybird's build without `get-task-allow`. With `--sign IDENTITY`, it uses
    Ladybird's release entitlements and the hardened runtime, which notarization needs.
- **The application's name.** Outside an app bundle, macOS names an application by its executable,
  as `lazybird`, unless the executable carries an Info.plist. `crates/lazybird/build.rs` links
  `crates/lazybird/Info.plist` into its `__TEXT,__info_plist` section, so the menu bar and the Dock
  say Lazybird when it runs from the build. It has no bundle identifier, since GPUI takes one to mean
  an app bundle; the bundle's own Info.plist has one.
- **The application's icon.** `icons/lazybird.icon` is an Icon Composer document; edit it in Icon
  Composer, which comes with Xcode. Without an app bundle, macOS has no asset catalog to render it
  from, so `crates/lazybird/build.rs` renders it at each size of an `.icns` with Xcode's `ictool`.
  `ictool` fills the whole canvas, so the build shrinks it to Apple's grid (an 824-pixel square in
  1024 pixels) and adds the shadow that macOS draws under a bundle's icon. Outside a bundle, `main.rs`
  gives that `.icns` to AppKit (`setApplicationIconImage:`) at startup, and the Dock shows it while
  Lazybird runs, in the default appearance only. In the bundle, macOS shows the asset catalog's icon,
  in each icon style.
- **Picture-in-picture.** Ladybird plays a video in picture-in-picture in a page of its own, which
  its UI shows in a window (`WebView::PictureInPictureWindow`). The bridge's
  `PictureInPictureInShell` (`bridge/PictureInPicture.cpp`) is that page's view, a tab whose ID is
  the video's tab's with the top bit set. It reports opening, resizing and closing through the
  `picture_in_picture` callback, and its page's frames and cursor as a tab's. With remote layers, it
  has a page host of its own. `picture_in_picture.rs` shows it in a GPUI pop-up window, which on
  macOS is a nonactivating panel above every window and on every space; `floating_window.rs` keeps
  it on screen when the app is inactive, makes it resizable and keeps the video's aspect ratio.
  Elsewhere it is a normal window. A press that the page doesn't cancel moves the window, so
  Ladybird's controls in it still work.
  - The button that pops a video out is a script (`browser/picture_in_picture_button.js`) that the
    browser runs in each page when it loads, with `lb_tab_run_script`. It is the page's own element,
    so its click counts as the user's and can call `requestPictureInPicture()`. Ladybird paints an
    element of `z-index: 2147483647` under a video, so the button's is lower.
  - Ladybird's controls in the window have no speed or volume, and the shell can't add to them. So
    the shell draws a speed button and a volume slider over them, where Ladybird's layout leaves
    room, and sets the video's speed and volume with a script in the video's tab. The page view
    tells the window where the pointer moves (`set_pointer_listener`), since a nonactivating panel
    hears of no moves over a native view.
- **Notifications.** Ladybird's `NotificationManager` handles a page's notifications, and a backend
  of the platform shows them (`bridge/Notifications.h`): on Linux Ladybird's
  `NotificationBackendFreedesktop`, through the desktop's notification daemon. On macOS, Ladybird's
  `NotificationBackendMacOS` uses the notification center, which works only in an app bundle. That
  backend keeps its state on the main thread, where the center answers, so
  `bridge/NotificationsMacOS.mm` creates and calls it there, and passes its reports to the engine's
  thread. A click that the page doesn't cancel brings its tab and window to the front (`show_tab`).
  A click on a notification whose page is gone opens the site in a new tab. While the automation
  channel is on, the engine keeps notifications off the desktop (`lb_engine_record_notifications`),
  and the channel's `click_notification` request clicks one.
- **The frosted new tab page.** GPUI can draw the system's blur behind a whole window
  (`WindowBackgroundAppearance::Blurred`, an `NSVisualEffectView`), but not behind one element. So
  while the active tab shows the new tab page at less than full opacity, the window draws the blur,
  the root view paints no background, and the page paints its background and gradient at the
  opacity the user set. The toolbar, sidebar and bookmarks bar keep their own opaque backgrounds.
  Otherwise the window is opaque again, since a transparent window costs more to draw.

### The profile

The profile is in `~/Library/Application Support/Lazybird/Profile` on macOS, and in
`$XDG_DATA_HOME/Lazybird/Profile` (`~/.local/share/Lazybird/Profile`) on Linux, apart from Ladybird's
own.
Ladybird keeps its settings, cookies, history and extensions there, and Lazybird keeps its own files
beside them:

| File                             | What it holds                                                  |
| -------------------------------- | -------------------------------------------------------------- |
| `lazybird-session.json`          | The windows, tabs and groups, to restore                       |
| `lazybird-bookmarks.json`        | The bookmarks, migrated from an older `lazybird-bookmarks.tsv` |
| `lazybird-ui.json`               | The interface's own state, such as the chosen themes           |
| `data/lazybird-tab-histories.db` | The back and forward history of each tab of the session        |
| `lazybird-themes/`               | The user's Zed theme files, and an `<id>/` for each installed extension |

The engine owns its profile, as Ladybird does: a second Lazybird started with the same profile hands
its URLs to the first and quits.

## Testing

`cargo test -p lazybird` runs the unit tests and the tests of the browser window's interface, in
under a second. Neither needs Ladybird, a display or the profile.

The interface tests are in `crates/lazybird/src/browser/ui_tests/`. Each opens a browser window on
GPUI's test platform, with `BrowserTest`:

- The engine is `Engine::recording()`, which runs nothing and records each command it is given as
  a `Command`. `BrowserTest::commands()` returns the commands since it was last called, so a test
  checks what the window asked the engine to do.
- `BrowserTest::send()` hands the window an `EngineEvent` through `Hub::dispatch`, as the engine's
  callbacks would, such as a passkey prompt or a tab that plays sound.
- `click`, `right_click`, `keys` and `type_text` drive the window as the user would. `click` finds
  its target by the element's debug selector (`.debug_selector(...)`), which GPUI records in debug
  builds only.
- `wait` moves GPUI's test clock, for what waits on a timer, as the tooltip's delay.
- `menu_items` and `choose_menu_item` read and pick from the menu that is open, by label. Under a
  test, GPUI draws every menu.

`Hub::init_for_test` starts the hub with no profile: it loads no session, bookmarks or interface
state, and saves none. Under a test, the window has no native page view, so its pages are the
copies of their frames, as on Linux. `frame` gives a tab a frame, as the engine would.

The tests run on GPUI's deterministic scheduler. `ITERATIONS=20 cargo test -p lazybird ui_tests`
runs each with 20 orderings of its tasks, and `SEED=n` repeats one.

### End-to-end tests

`mise run test:e2e` runs the tests in `crates/lazybird/tests/e2e/`, which start the browser with
the Ladybird engine. They check what the fake engine can't: that the bridge's callbacks and
commands match, and that Ladybird sends the events the browser expects. They need the Ladybird
build and a session that can show windows, so `cargo test` skips them (`#[ignore]`). On Linux,
an X11 server such as Xvfb will do; a few tests that need macOS, such as the window screenshots,
are left out there. Each
takes about a second. The clipboard test needs text on the system clipboard, since the engine asks
to paste only text.

Each test starts its own browser, with a temporary profile and home directory, on pages that a
server in the test serves. It drives the browser through the automation channel
(`browser/automation.rs`), which the browser opens only when `LAZYBIRD_AUTOMATION_SOCKET` names a
Unix socket. The channel takes a JSON request per line and answers each on a line:

| Request                                         | What it does                                                       |
| ----------------------------------------------- | ------------------------------------------------------------------ |
| `state`                                         | The window's tabs, what shows over the page, and where the page is |
| `events`                                        | The names of the engine's events since the last request            |
| `action`, `name`                                | Dispatches an action, as `lazybird::ViewSource`                    |
| `eval`, `script`                                | Runs a script in the active tab's page, returning its value        |
| `click_page`, `selector`                        | Sends the engine a click on the page's element                     |
| `tab_menu`, then `menu`, `item`                 | Opens the active tab's menu, and picks an item of it               |
| `answer`, `prompt`, `accept`, `choice` or `pin` | Answers a dialog, passkey step, Paste button or permission         |
| `mouse`, `action`, `x`, `y`                     | Clicks, double-clicks, presses, drags or moves the mouse           |
| `scroll`, `x`, `y`, `dy`                        | Scrolls by pixels, as a touchpad does                              |
| `pinch`, `x`, `y`, `steps`, `delta`             | Pinches, as on a touchpad                                          |
| `key`, `keys`, or `type`, `text`                | Presses keystrokes, as `secondary-l enter`, or types text          |
| `resize`, `width`, `height`, `steps`            | Resizes the window in steps, as a drag of its corner does          |
| `activate`                                      | Brings the window to the front                                     |
| `click_notification`, `title`                   | Clicks the last notification with the title, as the user would     |
| `site_settings`, `menu`                         | Opens the site settings panel, and its autoplay menu               |
| `page_screenshot`, `action`                     | Starts a screenshot of the page, or does what its buttons do       |
| `screenshot`, `path`                            | Writes a PNG of the window as the screen shows it, on macOS only   |

The input requests give the window input as a user would, at points of the window from its top
left; `state` says where the page is in it. AppKit delivers the mouse buttons' events, which reach
the native page view as well as GPUI. Moves, scrolls, pinches and keys go to GPUI's window, as
AppKit's would, because AppKit can't be given them: it reports only the moves that the pointer
really makes, and has no way to make a gesture. `automation.rs` lists each request's fields.

The tests mostly check state. `state` says both what a tab shows (`muted`) and what the engine said
last (`engine_muted`), so a test sees whether a command reached the engine. A screenshot shows the
page only with copied frames, since the remote layers show blank in it, so a test starts the
browser with `Frames::Remote` only to check the native page view.

The channel can also drive a browser by hand. Start it with `LAZYBIRD_AUTOMATION_SOCKET` set, and
send it requests with `nc`:

```sh
LAZYBIRD_AUTOMATION_SOCKET=/tmp/lazybird.sock mise run dev:copy
printf '{"op":"screenshot","path":"/tmp/window.png"}\n' | nc -U /tmp/lazybird.sock
```

## Known gaps

- `data:` URLs can't be saved from a context menu, as in Ladybird's own UI.
- Find doesn't reach frames of other sites: Ladybird's find searches only the page's own process,
  and the script can't read them.
- On Linux, pages are copies of their frames, which cost a copy and an upload each frame, and the
  window's resizing isn't synchronized with the page. A Linux remote layer would need the Compositor
  to share its textures (dmabuf) and GPUI to show a texture of another process.
- An extension's popup window (`windows.create({ type: "popup" })`) opens as a normal window. A
  minimized window doesn't report that it is minimized, since GPUI can't tell.
- Picture-in-picture's speed and volume controls start at normal speed and full volume, whatever
  the video's are, and don't reach a video in a frame of another site. On Wayland the window doesn't
  float above the others.
- On Linux, the file picker doesn't filter by the page's `accept`, the system colors are the defaults,
  swipes between pages don't exist, the automation channel can't take screenshots, and the pages'
  hidden and image cursors show as the arrow.
