# Working on Lazybird

Lazybird is a web browser for macOS and Linux, with a Windows build in the works: a GPUI shell around the Ladybird engine. Read
[docs/architecture.md](docs/architecture.md) for how it is put together, and
[docs/building.md](docs/building.md) for the build. This file has the rules and the traps.

- Code that only macOS can run sits behind `cfg(target_os = "macos")`, with a stand-in of the same
  interface elsewhere. A macOS build doesn't compile the Linux side: check a change there with a
  Linux build, and the bridge with Ladybird's Linux build. `mise run test:linux` does both in a
  container.
- A macOS build doesn't compile the Windows side either. The workflow `build-windows.yml` builds and tests it: run
  `gh workflow run build-windows.yml --ref main` for what is pushed to `main`.

## Commands

- `mise run build` (or `cargo build`) builds the app, and rebuilds the bridge when `bridge/` changed.
  Without mise, set `RUSTUP_TOOLCHAIN=1.100.0`.
- `mise run dev` runs it. `mise run dev:copy` paints copies of the frames, which screenshots and
  screen recordings can see; the remote layers show blank in them.
- Before each commit, run `mise run fmt` and `mise run check` (`lint`, `deny` and `test`), and fix what they
  report. After a change to the bridge or to how the browser handles the engine's events, also run
  `mise run test:e2e`, which starts the real browser and shows its windows.
- `mise run bundle` makes `target/release/Lazybird.app` on macOS (`script/bundle-macos`). Check a
  change to how the app finds Ladybird, or to the bundle, by running a copy of the app from outside
  the repository.
- `mise run ladybird` rebuilds all of Ladybird, which takes an hour or more. Don't run it unless
  Ladybird itself must change; `cargo build` is enough for the bridge.
- To update Ladybird, follow the `update-ladybird` skill in `.agents/skills/`. Pin only Ladybird's
  releases, and only move forward (`2027.1.0` → `2027.1.1` → `2027.2.0`). Pin a commit of `master`
  only when the user asks for it, and then leave it until a release contains it. A trial of the next
  release, before it is tagged, goes on a branch of its own, never on `main`.
- To update GPUI or gpui-component, follow the `update-gpui` skill there.

## Where changes go

- Don't edit `third_party/ladybird`. Ladybird is an unchanged submodule; work around it in
  `bridge/`.
- Changes to `third_party/gpui-component` and `third_party/gpui-base` are kept few, and each is
  marked with a `LAZYBIRD:` comment saying why.
- Don't change the CMake version in `mise.toml`: vcpkg then rebuilds every Ladybird dependency.
- A new file in `bridge/` must be added to the source list in `bridge/bridge.cmake`.

## The bridge's C interface

- `bridge/lazybird_bridge.h` is the C interface. `crates/ladybird_sys/src/lib.rs` declares it by
  hand, and the two must match exactly: the order and types of every struct field and function
  parameter. `crates/ladybird_sys/tests/header.rs`, which `mise run test` runs, compares them.
- An enum that the bridge casts to or from Ladybird's has a check for each value in
  `bridge/EnumChecks.cpp`.
- A new callback goes at the end of `LbCallbacks`, in the header and in `lib.rs`, and is filled in by
  `callbacks()` in `crates/lazybird/src/engine/callbacks.rs`. Its function goes in the file of its
  area in `engine/callbacks/`, and turns it into an `EngineEvent` (declared in `engine/events.rs`,
  with the types it carries in `engine/events/`).
- The bridge compiles with Ladybird's flags, including `-Werror` and
  `-Wmissing-designated-field-initializers`: a designated initializer lists every field.
- Commands to the engine go through `run_on_engine` or `run_on_tab`, which run them on the engine's
  thread, and drop them before the engine runs. State the engine needs from a window is sent again
  when the engine becomes ready.

## The GPUI app

- `Hub::dispatch` matches every `EngineEvent` variant, without a wildcard, so a new event has to be
  routed: a tab's events go through `send_to_owner`, which asks each `Browser::has_tab`.
- Never update another window, or open one, from inside a window's update. GPUI re-enters and
  panics with a double borrow. Defer it: `cx.defer(|cx| Hub::…)`.
- Don't call into the engine or update `App` synchronously from an AppKit callback; defer to the
  foreground executor.
- gpui-component's `Root` is not used, so its dialogs, notifications and anything else that needs
  `Root` panic. Draw those in the browser itself, as `prompts/dialogs.rs` does.
- gpui-component's theme is global. Each window applies its own theme when it becomes active, since a
  private window's differs.
- The browser's own controls keep the arrow cursor, as a native app's do: don't give them
  `cursor_pointer()`. Pages set their own cursor. The sites of the new tab page are the exception.
- An `absolute()` element without `top_0()` or `left_0()` stays at its static position.
- Private windows (`Privacy::Private`) leave nothing behind: no session, no closed tabs. Their tabs
  move only to other private windows. Only extensions that the user allowed to run in private
  windows show there; the bridge leaves the others out of the window's buttons.
- Lazybird's files in the profile are named `lazybird-*`: the shell's JSON files, found with
  `profile::profile_directory()`, and the bridge's databases in Ladybird's `data` directory. Read and
  write the JSON files with the functions of `profile.rs`, which survive a crash and keep a damaged
  file.
- A new command of `Engine` is a `Command` variant, carried out in `run()` (`engine/command.rs`), so
  a test's engine records it. Nothing outside `engine.rs` and `engine/` calls the bridge, except the page view and
  `resize_sync.rs`, which only run with a native page view.

## The website

- `website/` is the public website, for the people who use the browser, as README.md is. Write it in
  their words, without the implementation. Its own rules are in `website/AGENTS.md`.
- Before committing a change there, run `mise run website:fmt` and `mise run website:check`. The
  root `fmt` and `check` leave the website out, since CI builds the app without Node.

## Tests

- Test a change to the browser window's interface in `browser/ui_tests/`, with `BrowserTest`: send
  the `EngineEvent` the engine would (`send`, `frame`), drive the window as the user would (`click`,
  `right_click`, `keys`, `type_text`, `menu_items`, `choose_menu_item`), and check what shows and
  the `Command`s it gave (`commands`, which returns those since the last call). Don't call the method
  under test directly when an event or input reaches it. Under a test, GPUI draws every menu and the
  pages are copies of their frames.
- Give an element a test clicks or looks for a `.debug_selector(...)`. A `Button`'s selector is its
  ID.
- A UI test reads and writes nothing in the profile; `Hub::init_for_test` keeps it that way. Code that
  saves something checks that it has a file to save to, as `UiState` does.
- Wait with `BrowserTest::wait`, which moves the test clock, and write timers with
  `cx.background_executor().timer(...)`, which that clock drives. Never sleep in a test.
- After writing a test, break the code it covers by hand and watch it fail.
- An end-to-end test (`tests/e2e/`) checks what only the real engine shows: that a command reaches
  the bridge, or that Ladybird sends an event. Wait for a state with `wait_for` or `wait_for_eval`,
  never for a fixed time, and check what the engine reported, not what the browser shows before the
  engine answers. What the browser shows itself belongs in a UI test.
- What the automation channel can do grows with the tests that need it. It is off unless
  `LAZYBIRD_AUTOMATION_SOCKET` is set, and release builds don't have it; keep it that way.
- To see or drive a running browser by hand, use the automation channel, as docs/testing.md shows:
  its `screenshot` request captures the window, and its input requests click, type and scroll. The
  doc comment of `browser/automation.rs` lists the requests; keep it up to date. Run the browser
  with `mise run dev:copy` for screenshots to show the page.
- `state` reports both what a tab shows and what the engine said last (as `muted` and
  `engine_muted`), so an end-to-end test can see whether a command reached the engine.

## Licenses

- Lazybird's own code is MIT. A new source file in `bridge/` starts with the header of
  `lazybird_bridge.cpp` (`SPDX-License-Identifier: MIT`).
- Code adapted from Ladybird stays under Ladybird's BSD 2-Clause License. Give such a file the header of
  `View.cpp`, which names the Ladybird developers first.

## Writing

- Write a comment only when deleting it could cause a wrong change (external behavior, non-obvious guard, rejected simpler design, or workaround); update or delete comments your edit invalidates. Name symbols for the domain job from the caller's view, not the underlying API or generic buckets like `data`, `payload`, or `input`.
- [README.md](README.md) is for the people who use the browser: what it does and how, in their
  words, without the implementation. Update it when a change is something users notice.
  A new feature in its feature list is a name of a few words, as `Screen sharing`, with no
  explanation of how it works or what it lacks.
- [docs/](docs/) is for the people who work on it: the architecture, the build and the tests, as a
  short map. Leave out what the code and its comments already say. Update it when a change alters
  the map, such as a new part, task, environment variable or profile file.
- Commit messages have a short subject that says what changed, in sentence case with no period, and
  a body that says why when it isn't obvious. Make one commit per logical change.
