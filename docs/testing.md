# Testing Lazybird

## Unit and UI tests

`mise run test` runs the unit tests and the tests of the browser window's interface, which take under
a second once built. They start no engine and need no display or profile, but the app links the
bridge, so the first run builds Ladybird if it isn't built yet. The nightly and release builds run
them too, and pull requests run them on Linux. On Windows, `build-windows.yml` runs them, and the
end-to-end tests, each night.

The UI tests are in `crates/lazybird/src/browser/ui_tests/`. Each opens a browser window on GPUI's
test platform with a fake engine. The test sends the window the events the engine would, drives it
as a user would, and checks what shows and which commands the window gave the engine.

The tests run on GPUI's deterministic scheduler. `ITERATIONS=20 cargo test -p lazybird ui_tests`
runs each with 20 orderings of its tasks, and `SEED=n` repeats one.

## End-to-end tests

`mise run test:e2e` runs the tests in `crates/lazybird/tests/e2e/`. They start the real browser
with the Ladybird engine, and check that the bridge and the browser agree with what Ladybird does.
They need the Ladybird build and a session that can show windows: on Linux, an X11 server such as
Xvfb will do. The clipboard test needs text on the system clipboard. Each test's browser starts in a
new profile that skips the welcome screen, unless it starts with `Browser::start_as_new_user`.

The sync test has a small server of its own. Set `LAZYBIRD_SYNC_URL` to run it with a real Lazybird Sync server, which
should have an empty database.

## The automation channel

The end-to-end tests drive the browser through a JSON channel on a Unix socket, which is off unless
`LAZYBIRD_AUTOMATION_SOCKET` is set. Release builds don't have it. You can use it by hand too:

```sh
LAZYBIRD_AUTOMATION_SOCKET=/tmp/lazybird.sock mise run dev:copy
printf '{"op":"screenshot","path":"/tmp/window.png"}\n' | nc -U /tmp/lazybird.sock
```

The doc comment at the top of `crates/lazybird/src/browser/automation.rs` lists the requests.

## Measuring copied frames

`LAZYBIRD_FRAME_TIMES=1` logs how many copied frames a page shows a second and how long each stage of a
frame takes, every five seconds while the page changes. The doc comment of
`crates/lazybird/src/frame_times.rs` says what the stages are. Measure a release build, as people
run it:

```sh
LAZYBIRD_FRAME_TIMES=1 cargo run --release
```

On macOS, add `LAZYBIRD_COPY_FRAMES=1`: the remote layers have no copied frames.
