<h1 align="center">Lazybird</h1>

<p align="center">
  <img src="icons/lazybird-circle.svg" alt="Lazybird logo: drinking bird" width="128">
</p>

<p align="center">
Web browser using <a href="https://ladybird.org">Ladybird</a> as an engine and <a href="https://github.com/zed-industries/gpui">GPUI</a> for an interface.
</p>

## Project goals

**This project, along with Ladybird, is experimental!** Use at your own risk.

- Simple, minimal UI
  - Some missing features can be added, but nothing busy.
- Use Ladybird as-is without any patches or changes
  - This is _not_ a fork of Ladybird! It is an alternate UI, replacing Qt with GPUI
  - This makes it simple to pull in updates from Ladybird
  - Issues found with Ladybird will be opened with the Ladybird team

I am mostly making this as a learning experiment and because I want it for my own use. Plus I really like [Zed](https://zed.dev/).

## Getting Lazybird

Currently, builds are DIY.

Requirements:

- [mise](https://mise.jdx.dev)
- macOS: Xcode 26+
- Linux: See [Ladybird's build instructions](third_party/ladybird/Documentation/BuildInstructionsLadybird.md)
- Windows: Coming eventually

Then:

```sh
mise install
mise run dev
```

This will build Ladybird then Lazybird and then start it up.

See [docs/building.md](docs/building.md) for more details.

`mise run bundle` can be used on macOS to build a `Lazybird.app`

Profiles are kept in `~/Library/Application Support/Lazybird/Profile` on macOS, `~/.local/share/Lazybird/Profile` on Linux.

**Note about Linux:** On Linux, GPUI can't directly display Ladybird's rendered pages, so for now Lazybird needs to copy each frame from GPU -> CPU -> GPUI. Expect scrolling and resizing to be a bit subpar on Linux for now.

## Keyboard shorcuts

| macOS        | Linux                             | Action                               |
| ------------ | --------------------------------- | ------------------------------------ |
| ⌘T / ⌘W      | Ctrl+T / Ctrl+W                   | New tab / close tab                  |
| ⌘N           | Ctrl+N                            | New window                           |
| ⇧⌘P          | Ctrl+Shift+P                      | New private window                   |
| ⇧⌘T          | Ctrl+Shift+T                      | Reopen the last closed tab or window |
| ⌘1 … ⌘8 / ⌘9 | Ctrl+1 … Ctrl+8 / Ctrl+9          | Quick tab switch                     |
| ⌘L           | Ctrl+L                            | Focus the URL bar                    |
| ⌘R           | Ctrl+R                            | Reload                               |
| ⌘[ / ⌘]      | Ctrl+[ / Ctrl+], or Alt+← / Alt+→ | Back / forward                       |
| ⌘= / ⌘- / ⌘0 | Ctrl+= / Ctrl+- / Ctrl+0          | Zoom in / out / reset                |
| ⌃Tab / ⌃⇧Tab | Ctrl+Tab / Ctrl+Shift+Tab         | Next / previous tab                  |
| ⌥⌘S          | Ctrl+Alt+S                        | Expand or collapse the sidebar       |
| ⌘D           | Ctrl+D                            | Add/remove bookmark                  |
| ⇧⌘B          | Ctrl+Shift+B                      | Show or hide the bookmarks bar       |
| ⌘Y           | Ctrl+Y                            | Show history                         |
| ⌘,           | Ctrl+,                            | Open settings                        |
| ⌘K ⌘T        | Ctrl+K Ctrl+T                     | Open theme picker                    |
| ⌘F           | Ctrl+F                            | Find in page                         |
| ⌘G / ⇧⌘G     | Ctrl+G / Ctrl+Shift+G             | Next / previous match                |
| ⌘\\          | Ctrl+\\                           | Open or close a split view           |
| ⇧⌘J          | Ctrl+Shift+J                      | Show downloads                       |
| ⇧⌘S          | Ctrl+Shift+S                      | Take a screenshot                    |
| ⌥⌘U          | Ctrl+Alt+U                        | View page source                     |
| ⌥⌘I          | Ctrl+Alt+I or Ctrl+Shift+I        | Open developer tools                 |

## Features

### New tab page

New tab page has a list of frequently visited sites.

Sites can be removed from the list, or the list can be turned off completely.

New tab page opacity can be controlled in its settings (bottom-right)

![New tab page](./screenshots/new-tab.png)

### Tab previews

Hover over a tab to show a preview of it.

![Tab preview](./screenshots/preview.png)

### Tab groups

Tabs can be grouped together. Groups can be named and given colors.

![Tab groups](./screenshots/groups.png)

### Split tabs

Tab view can be split to see two pages at once.

![Split](./screenshots/split.png)

### Reader mode

Click a buttont to get a distraction-free view of the current page using [Mozilla's readability library](https://github.com/mozilla/readability).

![Reader mode](./screenshots/reader.png)

### Screenshots

Take a screenshot of the page and copy it to the clipboard or save it to the downloads folder.

![Starting a screenshot](./screenshots/screenshot-1.png)

![Selecting a screenshot](./screenshots/screenshot-2.png)

### Zed themes

Since Lazybird is built with GPUI, it supports all the themes that [Zed](https://zed.dev/) does!

Included is a theme searcher that can search for all themes in the [Zed extensions marketplace](https://zed.dev/extensions?filter=themes) or using [Zed's theme builder](https://zed.dev/theme-builder)

![Selecting the Tokyo Night theme](./screenshots/themes-1.png)

![Selecting the Nord Light theme](./screenshots/themes-2.png)

### Video picture-in-picture button

Dedicated button to pop a video out into a hovering window that stays on top of everything else.

Volume and playback speed can be controlled from the floating window.

_Note:_ This will probably not work on every video.

![Picture in picture](./screenshots/picture-in-picture.png)

### Everything else

- History, downloads, bookmarks
- Find in page (with regex!)
- Browser extensions
- Veritcal tabs, horizontal tabs, URL bar in the vertical tabs
- Readable addresses: the URL bar shows domain names in their own script (unless they imitate another domain) and decodes `%`-escaped text
- Pinned tabs
- Built-in content blocking
  - You probably don't need ublock!
- Built-in search engines
- Developer tools
- Automatic tab unloading
- Mute/unmute tabs
- Passkeys
- Spellcheck with the macOS dictionary (macOS only for now)
- Private browsing
- Unit and e2e test suites
- Mute/unmute tabs
- Trackpad back/forward navigation and zoom
- Screen sharing: the system picks the screen or window to share, and a red button on the tab stops it
- Drag files from another app onto a page's drop zone to upload them, or onto the new tab page to open them (a file dropped elsewhere on a page doesn't open yet)

### Not included

- Password management
  - Use an extension like [Bitwarden](https://addons.mozilla.org/en-US/firefox/addon/bitwarden-password-manager/) or [Proton Pass](https://addons.mozilla.org/en-US/firefox/addon/proton-pass/)
- Form autofill (addresses, credit cards, etc)
- Printing
- Bookmark import from other browsers, bookmark syncing

---

<p align="center">
  <img src="screenshots/drinking.gif" alt="Drinking bird" width="320">
</p>

<p align="center">
  <em>The Z stands for Zed</em>
</p>
