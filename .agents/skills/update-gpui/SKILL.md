---
name: update-gpui
description: Update the GPUI that Lazybird builds on (a git revision pinned in Cargo.toml) and gpui-component, Longbridge's component library, which is a patched copy of a crates.io release in third_party/gpui-component, not a submodule. Covers moving the GPUI revision, refreshing the copy to a new release while keeping Lazybird's `LAZYBIRD:` changes, fixing breakage, testing and committing. Use when the user asks to update, bump or upgrade GPUI, gpui-component or gpui-kit, or asks how far behind they are.
---

# Updating GPUI and gpui-component

Lazybird's UI is GPUI plus Longbridge's gpui-component. They are pinned in two ways, and usually move together:

- **GPUI** is a git revision of `https://github.com/zed-industries/gpui`, written out in full in the root `Cargo.toml`:
  in `[workspace.dependencies]` for `gpui` and `gpui_platform`, and in `[patch.crates-io]` for every GPUI crate. The
  patch makes gpui-component, which depends on GPUI's crates.io release, use the same GPUI, so there is one GPUI in the
  build. **Every one of those `rev`s must be the same.**
- **gpui-component** is a copy of its crates.io release in `third_party/gpui-component`, which `[patch.crates-io]`
  points to. It is not a submodule: it is committed source. The copy differs from the release in a few places, each
  marked with a `LAZYBIRD:` comment: changes for GPUI's main branch, which the release isn't written against, and
  additions to its menu: an overlay on a submenu's row, for the folders in a bookmarks menu (longbridge/gpui-kit#5250
  asked for a part of it, and was declined for 1.x), the priority of a menu over another menu, and a public
  `set_opens_on_checked_item`. The crates it comes with (`gpui-kit-assets`,
  `gpui-component-macros`) come from crates.io unchanged, at the versions in `Cargo.lock`.
- **gpui-base**, which gpui-component is built on, is a copy of the same kind in `third_party/gpui-base`. It is there
  only for GPUI's `main`: since `520ce4d7`, `ScrollDelta` has pages and `pixel_delta` takes the viewport's size.

## 1. See where the pins are

Run `sh .agents/skills/update-gpui/status.sh`. It prints the GPUI revision against GPUI's `main`, GPUI's newest release
and which of the fixes in `main-only-fixes.txt` it has, the gpui-kit crates' versions against crates.io's newest, and
the `LAZYBIRD:` changes in the copy.

Decide what to update, and say it before changing anything:

- **GPUI only**, when a GPUI fix or feature is wanted and gpui-component has no new release.
- **gpui-component with GPUI**, when there is a new release. A gpui-component release is written against a GPUI
  release, and a new one often follows a GPUI change, so check that the GPUI revision you move to has what the new
  release needs, and update GPUI in the same change when it doesn't.

The user works on GPUI in `../gpui`. A GPUI change that Lazybird needs goes into GPUI, and Lazybird then pins the
revision that has it, rather than working around GPUI here.

### Moving to a GPUI release

Lazybird uses GPUI's `main` because of fixes that GPUI 0.3.0 does not have. `main-only-fixes.txt` lists them, and
`status.sh` prints whether GPUI's newest release has each one. When a release has all of them, tell the user, and
offer to pin that release in place of `main`:

- Pin the release's tag (as `v0.4.0`) in the same `rev`s, or use the crates.io release and delete the GPUI lines in
  `[patch.crates-io]`.
- When gpui-component's newest release is written against that GPUI release (`status.sh` prints which), the copy's
  `LAZYBIRD:` changes for GPUI's `main` (in `time_field.rs`, `scroll_mask.rs` and the `deprecated` lint) and the copy of
  gpui-base are not needed. If the menu changes are also gone, delete `third_party/gpui-component` and its patch line,
  and use the crates.io crate.
- Delete `main-only-fixes.txt` and this section, or keep in it only the fixes the release still does not have.

When Lazybird starts to need a fix that is only on `main`, add it to `main-only-fixes.txt`.

### Accessibility of long pages

GPUI takes every accessibility node of the window again on each draw, which made long pages scroll slowly. So
`pages_are_read()` in `crates/lazybird/src/page_accessibility.rs` keeps pages out of the tree on Windows, and on macOS
unless VoiceOver or Switch Control runs. `status.sh` prints the state of
[GPUI #1013](https://github.com/zed-industries/gpui/pull/1013), which sends only the changed nodes to the system. As
of 2026-12-31 it still collects all of them on each draw, so it may not be enough alone.

When it is merged and the revision you move to has it, tell the user, and measure before you change anything: scroll
https://en.wikipedia.org/wiki/List_of_stock_characters with `pages_are_read()` returning `true`, once with the native
page view and once with copied frames (`LAZYBIRD_COPY_FRAMES=1 LAZYBIRD_FRAME_TIMES=1`). The log must say
`Accessibility activated`, or the run measures nothing.

- If it scrolls as well as with pages left out, offer to remove `pages_are_read()`, `accessibility_windows.rs` and the
  known gap in `docs/architecture.md`, and delete this section and the check in `status.sh`.
- If it doesn't, leave pages out, and write here what is still slow.

If it is closed without a merge, tell the user, and look for what replaced it.

## 2. Move the GPUI revision

Replace the old revision with the new one everywhere in `Cargo.toml`, then update the lock file:

```sh
sed -i '' 's/OLD_REV/NEW_REV/g' Cargo.toml
grep -c NEW_REV Cargo.toml     # every GPUI crate's line
cargo update -p gpui
```

A new GPUI crate that gpui-component or GPUI's other crates depend on needs a `[patch.crates-io]` line too: `cargo tree
-d` lists crates built twice, and a GPUI crate in it (from crates.io and from git) is missing its patch.

Read what changed in GPUI's public API between the revisions, and its release notes:

```sh
git -C ../gpui log --oneline OLD_REV..NEW_REV
ls ../gpui/release_notes/
```

GPUI keeps a deprecated alias of a renamed API for one release. The copy of gpui-component allows `deprecated` warnings
(`LAZYBIRD:` in its `Cargo.toml`), and Lazybird's own code doesn't: move Lazybird's code to the new names.

## 3. Refresh the copy of gpui-component to a new release

```sh
sh .agents/skills/update-gpui/refresh-gpui-component.sh NEW_VERSION
sh .agents/skills/update-gpui/refresh-gpui-component.sh NEW_VERSION gpui-base
```

When the new gpui-base builds unchanged with the pinned GPUI, delete `third_party/gpui-base` and its patch line instead.

The script downloads the old and the new release from crates.io, takes Lazybird's changes as the difference between the
copy's `src/` and the old release, replaces the copy with the new release, and applies the changes to it again. It
leaves a `.rej` file next to each file a change didn't apply to, keeps the changes in `third_party/CRATE.patch`,
and prints the `LAZYBIRD:` sections of the old `Cargo.toml`, which it doesn't apply.

Then:

- For each `.rej` file, see whether the new release still needs the change. The release may have taken it (as an
  upstream fix) or changed the code around it. Apply what's still needed by hand, with its `LAZYBIRD:` comment, and
  delete the `.rej` file.
- Add the `LAZYBIRD:` sections of the old `Cargo.toml` to the new one, if the release still needs them.
- Bump `gpui-component`, `gpui-kit-assets` and their versions in `[workspace.dependencies]`, and run `cargo update -p
  gpui-component -p gpui-base -p gpui-kit-assets -p gpui-component-macros`. Keep `default-features = false` and the
  `gpui-pre` feature: Lazybird uses the components built on GPUI, not gpui-fast.
- Delete the `third_party/*.patch` files once the copies build.
- Keep the changes in the copy few. A change Lazybird needs that other users of gpui-component would want, such as a
  bug fix, is worth offering to Longbridge (`https://github.com/longbridge/gpui-kit`, the `crates/component`
  directory), and the `LAZYBIRD:` comment then links to it.
- For each `LAZYBIRD:` change that applied, see whether the new release does the same thing itself. An addition applies
  cleanly even when the release made it unneeded, so no `.rej` file shows it. Delete such a change, and the code in
  Lazybird that calls it.

## 4. Build and fix

`cargo build`, then `cargo clippy --workspace --all-targets -- -D warnings`. Fix Lazybird's code for API changes. Where
a component changed its behavior, compare with the component's source in the copy.

Things in Lazybird that rely on GPUI's details, and break first:

- `crates/lazybird/src/page_view.rs` and `resize_sync.rs`: GPUI's native views on macOS.
- `browser/automation/appkit.rs`: GPUI's window handle, and how GPUI's macOS backend reads `NSEvent`s.
- gpui-component's `Root` isn't used, as AGENTS.md says, so a component that starts to need it panics. Draw that in the
  browser instead.
- The UI tests use GPUI's test platform (`TestAppContext`, `VisualTestContext`, debug selectors).

## 5. Test

- `mise run fmt`, `mise run lint`, and `mise run test`. Also `ITERATIONS=20 cargo test -p lazybird ui_tests`, since a
  GPUI change can change the order its tasks run in.
- `mise run test:e2e`, which runs the real window and engine.
- Run `mise run dev:copy` and look at the parts gpui-component draws, through the automation channel's screenshots:
  the location bar and its suggestions, menus (the browser's, a page's context menu, a `<select>` popup and typing in
  it), the new tab page's opacity slider, the site settings panel's switches, and the theme picker. Check text input
  with an input method too.

## 6. Commit

Commit the GPUI revision, the copy of gpui-component, `Cargo.lock` and Lazybird's fixes together, so the commit builds.
Name what moved in the subject, as "Update GPUI to 0905f88" or "Update gpui-component to 1.1.0 and GPUI to 0905f88",
and in the body the API changes that needed fixing and the `LAZYBIRD:` changes that were dropped, kept or added, with
why. Update the `[patch.crates-io]` comment in `Cargo.toml` if it names the gpui-component version.
