# How Lazybird works

Lazybird is a GPUI shell around the Ladybird engine. This is a map of the parts; the code's comments
explain the details and the workarounds.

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
talks to. It starts Ladybird's helper processes (WebContent, the Compositor, networking) from the
Ladybird build, or from the app bundle.

## The parts

- **`third_party/ladybird`**: Ladybird, as an unchanged git submodule.
- **`bridge/`**: C++ against Ladybird's `LibWebView`. `Engine` subclasses `WebView::Application`,
  and each tab is a `View`, a `HeadlessWebView`. `lazybird_bridge.h` is its C interface. The bridge
  builds as part of Ladybird's CMake build, with Ladybird's flags.
- **`crates/ladybird_sys`**: the Rust declaration of that C interface, written by hand.
- **`crates/lazybird`**: the GPUI app.
  - `engine.rs` sends commands to the engine (`engine/command.rs`), and `engine/callbacks.rs` turns its callbacks
    into `EngineEvent`s (`engine/events.rs`). `engine/callbacks/` and `engine/events/` have the same files, one for
    each area.
  - `hub.rs` owns the engine and what the windows share, and sends each event to its window.
  - `browser.rs` and `browser/` are a browser window and its parts. `tabs/`, `sidebar/`, `extensions/`, `prompts/` and
    `screenshot/` hold the larger ones, and `scripts/` the scripts that Lazybird runs in pages.
  - `key_bindings.rs` and `menu_bar.rs` have the app's shortcuts and menus.
- **`third_party/gpui-component`** and **`third_party/gpui-base`**: copies of Longbridge's component
  library and the crate it is built on, with the few changes Lazybird needs marked `LAZYBIRD:`.
- **`website/`**: the public website, an Astro site with Starlight, deployed to Cloudflare. It is
  separate from the app: nothing in the build uses it.

## Showing pages

On macOS, each page shows in a native view (`page_view.rs`) whose layer holds a `CALayerHost` for
the Compositor's CoreAnimation context. The frames go to the screen through the window server and
never pass through Lazybird. `resize_sync.rs` holds the page's frames while the window resizes, so
page and window move together.

On Linux there is no such remote layer, so each frame is copied out of the Compositor and painted as
a GPUI image (`page.rs`). `LAZYBIRD_COPY_FRAMES=1` does the same on macOS.

Everything a page asks the browser to show, such as `<select>` options, dialogs and permission
prompts, is drawn in GPUI over the page.

## Where features live

Ladybird leaves several things to its UI. Lazybird does them as Ladybird's Qt UI does, usually with
the same Ladybird classes:

- **History and location bar suggestions**: `bridge/Places.cpp`, in Ladybird's `History` database.
- **Location bar**: Ladybird's `Omnibox` decides what completes, which rows show and where Enter goes.
  `bridge/Omnibox.cpp` runs it on the main thread, without the engine, and `browser/location_bar.rs` tells it what the
  user does and draws the result.
- **Tab histories** (back and forward across restarts): `bridge/TabHistories.cpp`.
- **Extensions**: `bridge/Extensions.cpp` and `browser/extensions.rs`, with the toolbar buttons and
  the windows that extensions open in `browser/extensions/`. An extension's sidebar shows beside the pages
  (`browser/extensions/sidebar.rs`), in a page host of its own.
  `browser/extension_menus.rs` has the items that they add to the menus, which can change while a menu is open.
  Text after an extension's keyword in the location bar goes to the extension (`bridge/Omnibox.cpp`).
  `browser/scripts/firefox_add_ons_site.js` lets the Firefox add-ons site install its extensions: `Hub` passes an
  `.xpi` file downloaded from there to Ladybird, which asks the user.
  `bridge/Places.cpp` answers what extensions ask of the history and the bookmarks, and `Hub` what they ask of the
  closed tabs.
- **Notifications, media controls, location, clipboard, opening other apps, system colors, system preferences,
  spellcheck**: one bridge file per platform, such as `NotificationsMacOS.mm` and `NotificationsFreedesktop.cpp`.
- **Bookmarks**: Ladybird's `BookmarkStore` keeps them. `bridge/Bookmarks.cpp` sends each change to the shell,
  where `bookmarks.rs` holds a copy to show, and answers Ladybird's about:bookmarks page, which also imports and exports them. What needs a
  window goes to `browser/bookmarks_page.rs`.
- **Sync** of the bookmarks, the history and the open tabs (`sync.rs`), through a server that the user runs. The server is in its own
  repository, `lazybird-sync`. It gets only encrypted records, so the browser does all the merging:
  `sync/bookmarks.rs` and `sync/history.rs` decide what wins. Each machine has one record of its
  open tabs (`sync/machines.rs`), which only it writes, and `browser/tab_view/other_devices.rs` lists those of the
  others. `sync/code.rs` derives the keys, and `sync/server.rs`
  makes the requests. `bridge/Places.cpp` and `bridge/Bookmarks.cpp` report the changes and apply those of other
  machines. The dialog is `browser/sync_dialog.rs`.
- **The screen of a crashed page**: `browser/crash_screen.rs`.
- **Picture-in-picture**: `bridge/PictureInPicture.cpp` and `picture_in_picture.rs`.
- **Screen readers**: `bridge/ViewAccessibility.cpp` keeps each tab's accessibility tree with Ladybird's
  `AccessibilityTreeManager`, and sends it and its changes to the shell. `page_accessibility.rs` puts the active tab's
  tree into GPUI's AccessKit tree, inside the window's own. The browser asks for a tree only while an assistive
  technology reads the window: on macOS, VoiceOver or Switch Control.

Lazybird adds some features Ladybird doesn't have:

- **Reader view** uses Mozilla's Readability (`browser/readability`).
- **Find with whole words and regular expressions** runs a script in the page
  (`browser/scripts/find_in_page.js`).
- **Themes** come from Ladybird's color themes and Zed's theme extensions (`theme.rs`,
  `zed_themes.rs`, `browser/theme_browser.rs`). An extension can color the bars of a window over its theme
  (`extension_colors.rs`), but not in private windows or with high contrast.
- **Updates** to the latest GitHub release (`updates.rs`): Sparkle on macOS (`sparkle.rs`), and on Linux a check of
  GitHub's API, after which an AppImage replaces itself. On Windows, the newer installer
  (`script/windows/installer.iss`) replaces the browser once it quits. `docs/building.md` has how releases feed them.
- **Welcome screen** (`browser/welcome.rs`): the first window of a new profile shows it until Ladybird's first run is
  complete. Its choices go to Ladybird's settings.
- **Downloads of earlier runs**: Ladybird keeps only the downloads it can still resume.
  `bridge/DownloadHistory.cpp` keeps those that ended, for the downloads panel and about:downloads.

## The profile

The profile is in `~/Library/Application Support/Lazybird/Profile` on macOS and in
`$XDG_DATA_HOME/Lazybird/Profile` on Linux and in `%LOCALAPPDATA%\Lazybird\Profile` on Windows. Ladybird keeps its settings, cookies, history,
bookmarks (`config/Bookmarks.json`) and extensions there. Lazybird's own files are named `lazybird-*`:

| File                             | What it holds                                   |
| -------------------------------- | ----------------------------------------------- |
| `lazybird-session.json`          | The windows, tabs and groups, to restore        |
| `lazybird-ui.json`               | The interface's own state, such as the themes   |
| `lazybird-sync.json`             | The sync key, and what the last sync left       |
| `lazybird-themes/`               | Zed theme files and installed theme extensions  |
| `data/lazybird-tab-histories.db` | The back and forward history of each tab        |
| `data/lazybird-downloads.db`     | The downloads that ended                        |

A JSON file that can't be read is renamed to end in `.damaged`, and Lazybird starts without it.

Private windows leave nothing in the profile.

## Known gaps

- On Linux, pages are copies of their frames, which costs a copy and an upload each frame, and
  resizing isn't synchronized with the page. A remote layer there would need the Compositor to share
  its textures (dmabuf) and GPUI to show another process's texture.
- Pages can't lock the pointer where they are copies of their frames, as on Linux: GPUI reports
  only where the pointer is, not how far the mouse moved. A lock there would need the Wayland
  pointer-constraints and relative-pointer protocols, or an X11 pointer grab.
- On Linux, the system colors are the defaults, swipes between pages don't exist, and hidden and
  image cursors show as the arrow.
- Windows has the gaps of Linux, as pages are copies of their frames there too, but it
  has the system's colors. It also has no media controls, spell checker, location or passkeys yet. The browser draws the window's buttons itself (`window_controls.rs`).
- The file picker is the system's, as GPUI opens it, and waits on GPUI for three things. It offers
  every file, whatever the page's `accept` or an extension's installation asks for
  ([GPUI discussion #939](https://github.com/zed-industries/gpui/discussions/939)). It stays open
  when its page or tab closes, and the files chosen then go nowhere, since GPUI can't close it. On
  macOS, choosing a Finder alias gives the page the alias file, not the file it points to, since
  GPUI turns off `resolvesAliases`. Nobody has asked GPUI for the last two yet.
- On macOS, the Dock's Quit, a logout and a shutdown quit without asking the pages, so a page can't
  warn about unsaved changes, as it does for the Quit command and a closed window. GPUI has no hook
  to refuse these ([GPUI discussion #455](https://github.com/zed-industries/gpui/discussions/455)).
- Find doesn't reach frames of other sites.
- Clearing the download history in about:settings leaves the downloads of earlier runs: Ladybird
  doesn't tell its UI that it cleared it.
- `data:` URLs can't be saved from a context menu, as in Ladybird's own UI.
- The system's input methods don't compose text in an extension's sidebar, and the menu bar has no items for the
  sidebars: they are in the browser menu.
- An extension's popup window (`windows.create({ type: "popup" })`) opens as a normal window, and a
  minimized window doesn't report that it is minimized.
- Picture-in-picture's speed and volume controls start at normal speed and full volume, and don't
  reach a video in a frame of another site. On Wayland its window doesn't float above the others.
- Screen readers read the pages' nodes and their names, but have no text ranges in them: AccessKit wants text runs with
  character positions, which Ladybird has (`AccessibilityTextGeometry`) and the bridge doesn't pass yet. VoiceOver's
  rotor and its commands that jump to the next heading or link don't work in pages, since AccessKit's macOS adapter
  doesn't answer `AXUIElementsForSearchPredicate`.
- GPUI builds the whole AccessKit tree again each frame, so a very large page (50,000 nodes) costs about 25 ms a frame
  while a screen reader runs. More programs than screen readers ask for the tree, so until GPUI takes only the changes,
  pages are never in it on Windows, and on macOS only for VoiceOver and Switch Control, not for Voice Control. The pages of a split, an extension's popup and its sidebar aren't in the tree yet.
