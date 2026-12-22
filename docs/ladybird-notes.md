# Ladybird notes

Problems in Ladybird that Lazybird waits on. After each update of Ladybird, check each issue here. When an issue is
fixed, do what its entry says and remove the entry.

## A drop that the page doesn't take never reaches the UI

Not filed yet. Seen at Ladybird `eab78f4ec19`.

When files are dropped on a page that doesn't cancel the `drop` event, `EventHandler::handle_drag_and_drop_event`
returns `EventResult::Cancelled`. `ViewImplementation::did_finish_handling_input_event` returns early on `Cancelled`,
so `on_finish_handling_drag_event` never runs. Ladybird's Qt UI opens the dropped files from that callback, so it
doesn't open them either. Lazybird passes dropped files to the page (`bridge/ViewInput.cpp`), but can't tell a drop
that the page took from one that it ignored.

When it is fixed: set `on_finish_handling_drag_event` in `View`, and open the dropped files in the tab as Ladybird's
Qt UI does (`BrowserWindow::initialize_tab_view`), through a new callback.
