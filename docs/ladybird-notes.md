# Ladybird notes

Problems in Ladybird that Lazybird waits on. After each update of Ladybird, check each issue here. When an issue is
fixed, do what its entry says and remove the entry.

## Root scrollbar covers a nested scroller's scrollbar (LinkedIn)

[LadybirdBrowser/ladybird#19418](https://github.com/LadybirdBrowser/ladybird/issues/19418), filed at Ladybird
`97e5bcdb598`.

On LinkedIn's feed, after two clicks on Home, LinkedIn adds a hidden live region (`#sdui-a11y-announcer`, absolute, no
`top`) below the content. The document becomes 1px taller than the viewport. The root's overlay scrollbar (from
`body { overflow: auto }`) then covers the scrollbar of `main#workspace` and takes its hovers and drags. It shows as
one full-height bar that does not move the feed. Ladybird's own UI does the same, so Lazybird needs no change.
Related: #18071, which has a different cause. It possibly started with PR #16891, which shows overlay scrollbars on
hover.

When it is fixed: check the feed in Lazybird. The issue has a reduced test page.

## A drop that the page doesn't take never reaches the UI

Not filed yet. Seen at Ladybird `eab78f4ec19`.

When files are dropped on a page that doesn't cancel the `drop` event, `EventHandler::handle_drag_and_drop_event`
returns `EventResult::Cancelled`. `ViewImplementation::did_finish_handling_input_event` returns early on `Cancelled`,
so `on_finish_handling_drag_event` never runs. Ladybird's Qt UI opens the dropped files from that callback, so it
doesn't open them either. Lazybird passes dropped files to the page (`bridge/ViewInput.cpp`), but can't tell a drop
that the page took from one that it ignored.

When it is fixed: set `on_finish_handling_drag_event` in `View`, and open the dropped files in the tab as Ladybird's
Qt UI does (`BrowserWindow::initialize_tab_view`), through a new callback.
