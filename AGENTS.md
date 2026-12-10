# Working on Zadybird

Zadybird is a macOS web browser: a GPUI shell around the Ladybird engine. Read
[DEVELOPMENT.md](DEVELOPMENT.md) for how it is put together. This file has the rules and the traps.

## Commands

- `mise run build` (or `cargo build`) builds the app, and rebuilds the bridge when `bridge/` changed.
  Without mise, set `RUSTUP_TOOLCHAIN=1.100.0`.
- `mise run dev` runs it. `mise run dev:copy` paints copies of the frames, which screenshots and
  screen recordings can see; the remote layers show blank in them.
- Before each commit, run `mise run fmt`, `mise run lint` and `cargo test -p zadybird`, and fix what
  they report.
- `mise run ladybird` rebuilds all of Ladybird, which takes an hour or more. Don't run it unless
  Ladybird itself must change; `cargo build` is enough for the bridge.

## Where changes go

- Don't edit `third_party/ladybird`. Ladybird is an unchanged submodule; work around it in
  `bridge/`.
- Changes to `third_party/gpui-component` are kept few, and each is marked with a `ZADYBIRD:`
  comment saying why.
- Don't change the CMake version in `mise.toml`: vcpkg then rebuilds every Ladybird dependency.
- A new file in `bridge/` must be added to the source list in `bridge/bridge.cmake`.

## The bridge's C interface

- `bridge/zadybird_bridge.h` is the C interface. `crates/ladybird_sys/src/lib.rs` declares it by
  hand, and the two must match exactly: the order and types of every struct field and function
  parameter.
- A new callback goes at the end of `ZbCallbacks`, in the header and in `lib.rs`, and is filled in by
  `callbacks()` in `crates/zadybird/src/engine.rs`, which turns it into an `EngineEvent`.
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
  `Root` panic. Draw those in the browser itself, as `page_dialogs.rs` does.
- gpui-component's theme is global. Each window applies its own theme when it becomes active, since a
  private window's differs.
- An `absolute()` element without `top_0()` or `left_0()` stays at its static position.
- Private windows (`Privacy::Private`) leave nothing behind: no session, no closed tabs. Their tabs
  move only to other private windows, and extensions' buttons are hidden in them.
- Zadybird's files in the profile are named `zadybird-*.json` and found with `profile_directory()`.

## Writing

- Comments and doc comments are plain, complete sentences that say what something is for or why it
  is so, not what the next line does. C++ comments that note an exception start with `NB:`.
- [README.md](README.md) is for the people who use the browser: what it does and how, in their
  words, without the implementation. Update it when a change is something users notice.
- [DEVELOPMENT.md](DEVELOPMENT.md) is for the people who work on it: architecture, the build, and
  how the parts work. Update it when a change alters any of those.
- Commit messages have a short subject that says what changed, in sentence case with no period, and
  a body that says why when it isn't obvious. Make one commit per logical change.
