# Lazybird

<img src="icons/lazybird.svg" alt="The Lazybird logo: a red bird in a blue top hat" width="128">

A web browser for macOS and Linux built on the [Ladybird](https://ladybird.org) engine, with an interface
made in [GPUI](https://github.com/zed-industries/gpui), the UI framework of the Zed editor. Tabs go
in a sidebar or along the top, and Lazybird can use themes made for Zed.

Lazybird is a proof of concept, and there are no ready-made builds yet. It's made on macOS. On
Linux, it runs on X11 and Wayland, with a few gaps that [What's missing](#whats-missing) lists.

## Getting Lazybird

You build Lazybird yourself. You need [mise](https://mise.jdx.dev), which installs most of the
build tools. On macOS, you also need Xcode 26 or newer. On Linux, you need the packages that
[Ladybird's build instructions](third_party/ladybird/Documentation/BuildInstructionsLadybird.md)
list for your distribution, including Qt 6.10 or newer. In a clone of this repository:

```sh
git submodule update --init
mise install
mise run ladybird   # The first build takes an hour or more, and needs about 50 GB of disk.
mise run dev        # Or: mise run dev https://ladybird.org
```

After that, `mise run dev` builds and starts Lazybird. [DEVELOPMENT.md](DEVELOPMENT.md) has more
about the build.

On macOS, `mise run bundle` makes `Lazybird.app` in `target/release`, with all of Ladybird inside it.
Move it to Applications and use it as any other app: it can be your default browser (System
Settings → Desktop & Dock → Default web browser), and its icon follows the dark and tinted icon
styles. It is signed only for your Mac, so to give it to someone else, sign it with a Developer ID
(`script/bundle-macos --sign "Developer ID Application: …"`) and have Apple notarize it.

## Keys

On Linux, Ctrl takes the place of ⌘, and Alt+← and Alt+→ also go back and forward.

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
| ⇧⌘S          | Take a screenshot of the page             |
| ⌥⌘U          | View the page's source                    |
| ⌥⌘I          | Open the developer tools                  |

## Tabs and windows

- **Where the tabs are** follows the Tabs section of `about:settings`: along the top, in a sidebar
  on the left or the right, or in a sidebar that also holds the toolbar while it is open.
- **Sidebar.** Drag its inner edge to resize it, and double-click the edge for the default width.
  Collapsed, the sidebar is a narrow rail of the tabs' icons. With "Expand on hover" in the
  settings, resting the pointer on the rail slides the full list out until the pointer leaves.
  Drag the empty space under the tabs to move the window, or double-click it to zoom the window, as
  with a title bar.
- **Everything in the sidebar.** When the sidebar holds the toolbar, its bottom row has buttons
  that collapse the sidebar and list your bookmarks, and the extensions' buttons. A downloads
  button shows there while there is a download you haven't looked at yet.
- **Tab strip.** With the tabs along the top, drag a tab to move it, or onto a group's label to add
  it to the group. Click a label to collapse its group, and right-click it to name it, color it or
  close it.
- **A tab's menu** (right-click a tab) reloads, duplicates or pins the tab, opens it in a split
  view, adds it to a group or takes it out of one, moves it to another window, copies its link, and
  closes it, the other tabs, or the tabs below it. In the sidebar, dropping a tab on the top or
  bottom of another puts it before or after that one.
- **Pinned tabs** come first and show only their icons. They close only once unpinned.
- **Sound and recording.** A tab playing sound shows a speaker: click it to mute the tab, and again
  to unmute it. A tab's menu also has Mute Tab. A tab that uses your camera or microphone shows a
  red icon, and one that uses your location shows an arrow. Tabs that show only their icons, such as
  pinned tabs, show these as a small mark on the icon.
- **Tab groups.** Drag a tab onto another to put the two in a group, or onto a group's header to add
  it to that group. Drag a tab below the list to take it out of its group. Click a group's header
  to collapse it, and its `⋯` button to name it, color it, ungroup it, close it, or open a tab in
  it. Tabs that a page opens join the group of the page's tab.
- **Previews.** Rest the pointer on a tab to see a picture of its page.
- **Split view** (⌘\\) shows two tabs side by side. Click into a pane to make its tab the active
  one, and drag the divider to resize the panes. Drop a dragged tab on the right half of the page
  to open it beside the active one. In the tab list, the two tabs also share a row, as in Firefox.
  Showing another tab sets the split aside, and showing either of its tabs brings it back. Close
  Split View in either tab's menu ends it, and so does dragging one of its tabs out of the row.
  Drop another tab on a tab of the row to put it in that tab's place.
- **Windows.** ⌘N opens another window, with tabs of its own. Closing a window's last tab closes the
  window, unless it is the only one.
- **Private windows** (⇧⌘P) are violet. They keep no history, and share no cookies or site data
  with your other windows. Once the last private window closes, everything it kept is gone: cookies,
  site data, its downloads, and the zoom levels you set. Links that a private page opens stay in a
  private window. Extensions don't run in private windows, so their buttons are hidden there.
- **The browser's menu** (the button at the end of the toolbar) opens a new window or a private
  one, the downloads, the extensions, find in page and the settings. Its zoom row zooms the page:
  − and + change the zoom, and clicking the percentage resets it.
- **Sessions.** If "Restore previous session" is on in the settings, Lazybird opens your windows,
  tabs and groups again when it starts, each tab with its back and forward history. Otherwise only
  the pinned tabs come back. Restored tabs load when you first show them. ⇧⌘T reopens the tabs and
  windows you closed, the last first, with their back and forward history.
- **Unloaded tabs.** To save memory, a tab that stays hidden for two hours unloads, as in
  Ladybird. The Memory section of the settings changes the time, or turns this off. Unload Tab in
  a tab's menu unloads a tab now, and with it the other tabs of the same site, which the item
  counts. The item is off for a tab that would stay loaded. An unloaded tab shows its icon faded
  in a dashed ring, and loads again when you show it, with its back and forward history. Tabs that
  play sound or use your camera, microphone or location do not unload by themselves. Tabs with
  text you typed, pinned tabs and the tabs of private windows stay loaded.

## Bookmarks

- Click a bookmark to open it, or ⌘-click or middle-click it to open it in a new tab.
- Right-click a bookmark to open it, copy its link, edit its name or address, move it into a folder,
  or delete it.
- Folders open as menus, with the folders in them as submenus. A folder can also open all its
  bookmarks in new tabs or in a new window.
- Drag a bookmark onto a folder to put it in the folder, or onto another bookmark to put it before
  that one.
- The bar is above the page, beside the sidebar rather than over it.
- Right-click the bar to add a bookmark or a folder, or to choose when the bar shows: always, only on
  the new tab page, only while the pointer is over the toolbar, or never. ⌘⇧B shows or hides it, and
  the Appearance section of Ladybird's settings (`about:settings`) has the same choice. With no
  bookmarks yet, the bar says how to add one.

## Location bar and history

- The location bar hides `https://` and `www.` until you click into it, and warns you of pages that
  are not secure. The star in it bookmarks the page.
- **Site settings.** The button at the start of the location bar shows the settings of the page's
  site: the permissions you gave or refused it, whether its media may play on its own, dark mode
  for it, and content blocking, with what content blocking kept the page from loading. Changes
  go into Ladybird's settings, where "All site settings" leads.
- As you type, it suggests pages from your history, the browser's own pages, and your search
  engine's suggestions when they are on in the settings (Search). ↑ and ↓ move through them, Enter
  opens one, and Escape closes the list.
- It also completes what you type to a site you went to before by typing its address, as `redd` to
  `reddit.com`, with the site's icon and title. Once is enough. The completed part is selected, so
  typing on replaces it, Backspace removes it, and Enter opens the site. Private windows don't teach
  it anything.
- `about:history` lists your history, searches it, and removes pages from it.

## Appearance and themes

- Pages follow the system's light or dark appearance, and so do the browser's own pages.
- The browser's look follows the Appearance section of `about:settings`: the interface theme
  (System, Light or Dark), the color theme, which tints the browser as Ladybird's own interface
  does, and the color scheme that websites get.
- Lazybird > Theme… (⌘K ⌘T, as in Zed) picks a theme for the current appearance, and shows each
  one as you move through the list.
- Lazybird can use themes made for Zed. "Browse Zed themes…" at the bottom of the theme picker (or
  Lazybird > Browse Zed Themes…) turns the picker to Zed's theme extensions, as Zed's extensions
  page finds them. Open an extension to see its themes, click one to try it, and Use keeps it,
  installing the extension. Install and Remove manage extensions without trying them. The arrow
  goes back to your themes. Lazybird keeps its themes in its own profile, in `lazybird-themes`,
  apart from Zed's; drop a Zed theme file there to use your own.
- The new tab page shows the time, the date and the sites you visit most, over a gradient in the
  theme's color. It's frosted glass: what's behind the window shows through, blurred. Its
  settings button has a Background Opacity slider, from clear glass to solid, and can hide the
  sites. The × on a site removes it from the page, and the next site takes its place. Your history
  keeps it, and Show Removed Sites Again in the settings button's menu brings the sites back.

## Finding, downloads and gestures

- **Find in page** (⌘F) has toggles for matching case, whole words and regular expressions, and
  marks beside the scrollbar where the matches are. It finds text across links and other elements in
  a sentence, and in the frames of a page that come from the same site.
- **Downloads** show in a panel under the toolbar's downloads button, which shows their progress,
  or with ⇧⌘J. There you can pause, resume, cancel and retry them, and show their files. **Show All
  Downloads** opens Ladybird's `about:downloads` page.
- **Screenshots** (⇧⌘S, or the camera button next to the browser's menu) cover the page with a
  still of it. Drag out the part to keep, then move it or resize it by its handles, or pick **Save
  visible** for all of what shows or **Save full page** for the whole page. **Copy** puts the picture
  on the clipboard, and **Download** saves it as a PNG in your Downloads folder. Esc, or the button
  again, gives it up. Ladybird takes a whole page up to 16,384 pixels tall.
- **Swipe** two fingers left or right on the touchpad to go back or forward, where the page can't
  scroll that way. With **Swipe with three fingers** chosen for **Swipe between pages** in the
  Trackpad settings, swipe three fingers instead.
- **Pinch** on the touchpad to zoom into the page where your fingers are, and pinch out to go back.
  This magnifies the page as on a phone, and is separate from the zoom that ⌘= and ⌘- set. Pages
  that handle pinches themselves, such as maps, get them instead.
- **Resizing** the window resizes the page with it, without white edges.
- **Input methods** work in the page's fields, as for Japanese or Chinese, and dead keys type their
  accents.

## What pages can ask for

- **Context menus.** Right-click or Control-click. On macOS they are the system's menus. Links: open
  in a new tab, copy, download, or save as. Images: open, copy the image or its address, or save as.
  Video and audio: play, mute, show controls, loop, speed, picture in picture, or full screen. Text:
  copy, search, and copy a link that scrolls to the text and highlights it, and in fields cut,
  paste, select all and spelling suggestions. Elsewhere: back, forward and reload. Extensions can
  add their own items.
- **Dropdowns and suggestions.** A `<select>` opens its options under it and takes the keyboard:
  typing picks the option that starts with what you typed. A field's suggestions leave the keyboard
  to the field.
- **Dialogs.** A page's alerts, confirmations and prompts, and the question of whether to leave a
  page, show over its tab.
- **Form checks.** A field that doesn't take what you entered, as a required field left empty, says
  why in a bubble under it. The bubble goes away when you type, or after a few seconds.
- **Tooltips.** Rest the pointer on an element with a title to see it.
- **Links to other apps.** A link that another app opens, such as a Zoom or Slack link, asks before
  it opens the app. Email links open your mail app straight away, as in other browsers.
- **Reading the clipboard.** A page that wants to read what you copied shows a Paste button where
  you clicked. Only clicking it lets the page read the clipboard. It can be clicked a moment after it
  shows, so that a click meant for the page can't press it.
- **Passkeys.** Signing in with a passkey, or creating one, shows a card at the top of the page: pick
  an account or where to keep the passkey, touch your security key or scan the QR code with your
  phone, and enter a PIN when one is needed. Passkeys that Lazybird keeps are in this Mac's
  keychain. Passkeys from iCloud Keychain or other browsers aren't available, as in Ladybird.
- **Permissions.** A site that asks for the camera, the microphone, your location or notifications
  shows a card at the top of the page, with the devices to choose from where there are several.
- **Pickers.** Date, month, week and date-and-time fields open a calendar, and time fields take a
  typed time (9:30, 14:05, 2:05 pm). Color fields open swatches and a hex field. File fields open
  the system's open panel, which offers only the kinds of file the field accepts.
- **Save As** asks where to save with the system's save panel. A notice at the bottom of the page
  reports each finished or failed download, with a button that shows the file in the Finder.

## Developer tools

- **View Page Source** (⌥⌘U, the Develop menu, or a page's context menu) opens the page's source in
  a new tab.
- **Developer Tools** (⌥⌘I) are Ladybird's, and they show in Firefox: Lazybird starts Ladybird's
  developer tools server and opens Firefox connected to it, in a profile of its own. It uses
  `/Applications/Firefox.app`, or Firefox Developer Edition or Nightly when that isn't there. While
  Firefox is connected, a page's context menu has Inspect Element. Without Firefox, open
  `about:debugging` in any Firefox and connect to `localhost:6000`. Develop > Stop Developer Tools
  stops the server.

## Extensions

Ladybird runs WebExtensions. `about:extensions` (Lazybird > Extensions) installs, enables and removes
them. Installing asks for the extension's `.xpi` or `.zip` file. Unsigned extensions need "Allow
unsigned extensions" in the Advanced settings.

Extensions' buttons show in the toolbar, with their badges. A button opens its extension's popup
under it. The extensions button (the puzzle piece) opens a panel of every extension, with its icon,
as in Firefox: click one to open its popup, even when it isn't pinned to the toolbar; the pin next
to it pins or unpins it, and its "…" menu has its options.

Extensions can arrange your tabs and windows, as tab managers do: move, pin and show tabs, and open,
resize and close windows.

## Your data

Lazybird keeps your profile in `~/Library/Application Support/Lazybird/Profile` on macOS, and in
`~/.local/share/Lazybird/Profile` on Linux, apart from Ladybird's own: your history, cookies, settings, extensions, bookmarks and session. Lazybird used to
be called Zadybird, and before that Zedbird. The first time it starts, it moves a profile it finds
in `~/Library/Application Support/Zadybird` or `~/Library/Application Support/Zedbird` to the new
place.

Only one Lazybird runs with a profile at a time. Starting a second one opens its pages in the first.

## What's missing

- `data:` addresses can't be saved from a context menu, as in Ladybird.
- Find doesn't search frames that come from other sites.
- On Linux, pages scroll and resize less smoothly than on macOS, the file picker doesn't limit the
  files to the types a page asks for, the accent and selection colors are the defaults, copied text
  pastes without its formatting, and there are no swipes between pages.

## License

Lazybird is under the [MIT License](LICENSE.md). Some files in `bridge/` adapt code from Ladybird and
keep its BSD 2-Clause License; [LICENSE.md](LICENSE.md) lists them.
