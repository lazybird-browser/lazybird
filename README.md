<h1 align="center">Lazybird</h1>

<p align="center">
  <img src="website/public/lazybird-circle.svg" alt="Lazybird logo: drinking bird" width="128">
</p>

<p align="center">
<a href="https://lazybirdbrowser.com">lazybirdbrowser.com</a>
</p>

<p align="center">
Web browser using <a href="https://ladybird.org">Ladybird</a> as an engine and <a href="https://github.com/zed-industries/gpui">GPUI</a> for an interface.
</p>

![Lazybird with vertical tabs and tab groups in the sidebar, showing ladybird.org and Wikipedia's Drinking bird article side by side in a split view](./website/src/assets/screenshots/overview.png)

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

There are no releases yet, but the [nightly build](https://github.com/lazybird-browser/lazybird/releases/tag/nightly) has the latest changes for macOS (Apple Silicon) and Linux (x86_64). Nightly builds don't update automatically, but will warn when they are over two weeks old.

### Building it yourself

Requirements:

- [mise](https://mise.jdx.dev)
- macOS: Xcode 26+
- Linux: See [Ladybird's build instructions](third_party/ladybird/Documentation/BuildInstructionsLadybird.md)
- Windows: See [docs/building.md](docs/building.md)

Then:

```sh
mise install
mise run dev
```

This will build Ladybird then Lazybird and then start it up.

See [docs/building.md](docs/building.md) for more details.

`mise run bundle` can be used on macOS to build a `Lazybird.app`

Profiles are kept in `~/Library/Application Support/Lazybird/Profile` on macOS, `~/.local/share/Lazybird/Profile` on Linux and `%LOCALAPPDATA%\Lazybird\Profile` on Windows.

**Note about Linux:** On Linux, GPUI can't directly display Ladybird's rendered pages, so for now Lazybird needs to copy each frame from GPU -> CPU -> GPUI. Expect scrolling and resizing to be a bit subpar on Linux for now.

## Keyboard shortcuts

| macOS        | Linux                                               | Action                               |
| ------------ | --------------------------------------------------- | ------------------------------------ |
| ⌘T / ⌘W      | Ctrl+T / Ctrl+W or Ctrl+F4                          | New tab / close tab                  |
| ⌘N           | Ctrl+N                                              | New window                           |
| ⇧⌘P          | Ctrl+Shift+P                                        | New private window                   |
| ⇧⌘T          | Ctrl+Shift+T                                        | Reopen the last closed tab or window |
| ⌘1 … ⌘8 / ⌘9 | Ctrl+1 … Ctrl+8 / Ctrl+9                            | Quick tab switch                     |
| ⌘L           | Ctrl+L, Alt+D or F6                                 | Focus the URL bar                    |
| ⌘R           | Ctrl+R or F5                                        | Reload                               |
| ⇧⌘R          | Ctrl+Shift+R or Ctrl+F5                             | Reload without the cache             |
| ⌘.           | Ctrl+.                                              | Stop loading                         |
| ⌘[ / ⌘]      | Ctrl+[ / Ctrl+], or Alt+← / Alt+→                   | Back / forward                       |
| ⌘= / ⌘- / ⌘0 | Ctrl+= / Ctrl+- / Ctrl+0                            | Zoom in / out / reset                |
| ⌃Tab / ⌃⇧Tab | Ctrl+Tab / Ctrl+Shift+Tab, or Ctrl+PgDn / Ctrl+PgUp | Next / previous tab                  |
| ⌥⌘S          | Ctrl+Alt+S                                          | Expand or collapse the sidebar       |
| ⇧⌘A          | Ctrl+Shift+A                                        | Search the open tabs                 |
| ⌘D           | Ctrl+D                                              | Add/remove bookmark                  |
| ⇧⌘B          | Ctrl+Shift+B                                        | Show or hide the bookmarks bar       |
| ⌘Y           | Ctrl+Y or Ctrl+H                                    | Show history                         |
| ⌘,           | Ctrl+,                                              | Open settings                        |
| ⌘K ⌘T        | Ctrl+K Ctrl+T                                       | Open theme picker                    |
| ⌘F           | Ctrl+F                                              | Find in page                         |
| ⌘G / ⇧⌘G     | Ctrl+G / Ctrl+Shift+G, or F3 / Shift+F3             | Next / previous match                |
| ⌘\\          | Ctrl+\\                                             | Open or close a split view           |
| ⇧⌘J          | Ctrl+Shift+J or Ctrl+J                              | Show downloads                       |
| ⇧⌘S          | Ctrl+Shift+S                                        | Take a screenshot                    |
| ⌥⌘R          | Ctrl+Alt+R                                          | Open or close reader mode            |
| ⌃⌘F          | F11                                                 | Enter or leave full screen           |
| ⌥⌘U          | Ctrl+Alt+U or Ctrl+U                                | View page source                     |
| ⌥⌘I          | Ctrl+Alt+I, Ctrl+Shift+I or F12                     | Open developer tools                 |

## Features

### Tab previews

Hover over a tab to see a preview of its page.

![The preview of Wikipedia's Drinking bird article that shows when the pointer is on its tab](./website/src/assets/screenshots/tab-preview.png)

### Split tabs

Split the window in twain and see two websites at once.

![Wikipedia's Drinking bird article and an eBay listing side by side in one window](./website/src/assets/screenshots/split-view.png)

### Tab groups

Drag tabs into groups to stay organized.

![The sidebar with three tab groups: Drinking bird research and Shopping open, and Read later folded with 6 tabs](./website/src/assets/screenshots/tab-groups.png)

### New tab page

New tab page has a list of frequently visited sites.

Sites can be edited or removed. The list shows 4, 8 or 12 sites, or can be turned off completely.

New tab page opacity can be controlled in its settings (bottom-right)

![The new tab page with the time, the date and four frequently visited sites](./website/src/assets/screenshots/new-tab.png)

### Bookmark, history and tab sync

Sync bookmarks and history, and see the tabs that are open on your other devices, with [your own server](https://github.com/lazybird-browser/lazybird-sync). Your data is encrypted before it reaches the server.

![The Lazybird Sync window, showing the server, 130 bookmarks and 1,309 history items syncing, and a button to copy the sync key](./website/src/assets/screenshots/sync.png)

### Screenshot tool

Dedicated button to take screenshots and copy them to the clipboard or save them to your downloads.
Drag to select an area, or click a part of the page to select it.

![An area of a Wikipedia article selected for a screenshot, with Copy and Download buttons below it](./website/src/assets/screenshots/screenshot.png)

### Hundreds and hundreds of themes

Lazybird uses [GPUI](https://gpui.rs/), which means that every [Zed](https://zed.dev/) theme works in Lazybird.

See the full theme list of [themes in the Zed marketplace](https://zed.dev/extensions?filter=themes) or quickly make your own with [Zed's theme builder](https://zed.dev/theme-builder)

![The Zed theme list in Lazybird with a dark Nightfox theme, the pointer on Nordfox - blurred](./website/src/assets/screenshots/theme-1.png)

![The Zed theme list in Lazybird with a light theme, the pointer on Nord Light](./website/src/assets/screenshots/theme-2.png)

### Reader mode

Open pages in a distraction-free reader mode that uses [Mozilla's readability library](https://github.com/mozilla/readability)

![Wikipedia's Drinking bird article in reader mode, with buttons to close it, change the font and change the colors](./website/src/assets/screenshots/reader.png)

### Picture-in-picture button and enhanced controls

When hovering over videos, a dedicated button to open the video in picture-in-picture mode appears.

Video speed and volume can be controlled from the popup.

![A YouTube video with the picture-in-picture button on it, under the pointer](./website/src/assets/screenshots/picture-in-picture-button.png)

![A YouTube video playing in picture-in-picture, with its speed and volume controls](./website/src/assets/screenshots/picture-in-picture-controls.png)

### Browser extensions

Most Firefox extensions will work out of the box.

1. Find the extension in the [Firefox add-ons store](https://addons.mozilla.org/en-US/firefox/extensions/)
2. Click "Add to Lazybird"
3. Check what the extension can do, and click "Add"

To install an extension from a file, open Lazybird's extensions page and click "Install from file...".

![Lazybird's extensions page with three extensions installed and the Install from file button](./website/src/assets/screenshots/extensions.png)

### Everything else

- History, downloads, bookmarks
- Bookmark import and export
- Find in page (with regex!)
- Vertical tabs, horizontal tabs, URL bar in the vertical tabs
- Pinned tabs
- Tab view with search
- Tabs from other devices
- Built-in content blocking
  - You probably don't need ublock!
- Built-in search engines
- Developer tools
- Automatic tab unloading
- Unsaved changes warning
- Passkeys
- Private browsing
- Mute/unmute tabs
- Trackpad back/forward navigation and zoom
- Screen sharing
- Automatic updates
- macOS-only features, for now:
  - Always on top
  - Look Up definitions
  - Pointer lock (i.e. when playing games)
  - Spellcheck

### Not included

- Password management
  - Use an extension like [Bitwarden](https://addons.mozilla.org/en-US/firefox/addon/bitwarden-password-manager/) or [Proton Pass](https://addons.mozilla.org/en-US/firefox/addon/proton-pass/)
- Form autofill (addresses, credit cards, etc)
- Printing

---

<p align="center">
  <img src="screenshots/drinking.gif" alt="Drinking bird" width="320">
</p>

<p align="center">
  <em>The Z stands for Zed</em>
</p>
