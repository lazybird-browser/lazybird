---
name: update-ladybird
description: Update the Ladybird engine that Lazybird builds on, the third_party/ladybird submodule, to the newest Ladybird release, or to its master branch when the pin is already past that release, or try the branch of the next release early, then rebuild Ladybird, fix the bridge where Ladybird's API changed, test, commit, add the engine features that need the shell in commits of their own, and give the user a changelog. Use when the user asks to update, bump or upgrade Ladybird, to try its next release, or asks how far behind Ladybird the project is.
---

# Updating Ladybird

Lazybird builds on Ladybird from the submodule in `third_party/ladybird`, pinned to one commit. Updating Ladybird is
moving that pin, rebuilding Ladybird, and fixing the bridge (`bridge/`) where Ladybird's API changed. The submodule is
never edited: whatever breaks is worked around in `bridge/`.

## 1. See where the pin is

Run `sh .agents/skills/update-ladybird/status.sh`. It fetches Ladybird's tags, `master` and release branches, and
prints the pinned commit, the newest release, the release branch that has no release yet, if any, and `master`. It also
prints how many commits each is ahead of the pin, how many of those touch what the bridge uses, and whether the vcpkg
dependencies or the Rust toolchain change.

## 2. Choose what to move to

The pin only moves forward. Where it is decides what it moves to:

| Where the pin is | Move to |
| --- | --- |
| Behind the newest release: `pin → release` | The newest release |
| On the newest release | Nothing: tell the user, and stop |
| Past the newest release, before the next one: `release → pin → next release` | `origin/master` |

Releases are tagged `YYYY.WW.N` on a `release/YYYY.WW` branch, which is cut from `master` and then gets fixes picked
from it. Say what you chose, and why, before moving the pin. Running this skill is the request for either move, so
don't ask first.

To find where the pin is:

- **The pin is on a release branch**: it is behind when the newest release has a higher version. The status script still
  counts commits that a later release line lacks, because the picked fixes have other hashes there. List the ones
  without an identical patch, and check that the release has each of them in another form:

  ```sh
  git -C third_party/ladybird log --oneline --cherry-pick --right-only RELEASE...HEAD
  ```

- **The pin is a commit of `master`**: it is behind when the newest release contains it, and past it otherwise. This
  command succeeds when the release contains the pin:

  ```sh
  git -C third_party/ladybird merge-base --is-ancestor HEAD RELEASE
  ```

Never move to a release that doesn't contain a pin on `master`. Moving back can lose engine features or APIs the bridge
uses, and a profile that the newer Ladybird migrated may not open in the older one (see step 6).

One exception to moving to `master`: when the branch of the next release exists without a tag and contains the pin,
leave the pin for that release, and offer to try the branch as below. A newer `master` would be past the cut, and the
pin would miss that release. When the branch doesn't contain the pin, move to `master`.

### Try the next release early

Ladybird cuts a release branch a day or two before it tags `YYYY.WW.0` on it, usually on a Monday. When the status
script shows a release branch without a release, and the user asks for an update or a trial, offer to try that branch, or
do so when the user asked for the trial. A trial finds the breaks early, while Ladybird can still fix its own. `main`
keeps its pin.

1. The branch must be ahead of the pin, as a release must be: use `origin/release/YYYY.WW` for `RELEASE` above.
2. Work on a branch in this checkout, which must be clean first, as in step 3. The trial replaces Ladybird's build, so
   until `main` moves to the release, going back to `main` takes another `mise run ladybird`:

   ```sh
   git switch -c ladybird-YYYY.WW main
   git -C third_party/ladybird checkout --detach origin/release/YYYY.WW
   ```

3. Do steps 4 to 6, and commit the pin and the bridge's fixes on the branch. Don't fill gaps yet, and don't push the
   branch. Run the browser with `LAZYBIRD_PROFILE_DIR` set to a new directory: a development build otherwise uses the
   same profile as the installed Lazybird, and the newer Ladybird could migrate its databases.
4. Tell the user what broke, what you fixed, and which failures look like bugs of Ladybird, each with how to show it in
   Ladybird's own browser. Report a bug to Ladybird only when the user asks.

When `YYYY.WW.0` is tagged, take the trial to `main` without its commits, and move the pin to the release:

```sh
git switch main
git merge --squash ladybird-YYYY.WW
git -C third_party/ladybird checkout --detach YYYY.WW.0
```

Then go on with step 4, for what the release branch got since the trial. Once the update is committed, delete the
trial's branch with `git branch -D ladybird-YYYY.WW`.

## 3. Move the pin

The checkout must be clean first: `git status` in the superproject and in `third_party/ladybird` shows nothing.

```sh
git -C third_party/ladybird checkout --detach 2027.1.0   # or origin/master, as step 2 chose
```

## 4. Read what changed in what the bridge uses

Before building, look over what changed between the old pin and the new one in the parts of Ladybird that Lazybird
uses, so a break in the build is no surprise:

```sh
cd third_party/ladybird
git log --oneline OLD..NEW -- Libraries/LibWebView Libraries/LibWebCommon
git diff OLD NEW -- Libraries/LibWebView/ViewImplementation.h Libraries/LibWebView/HeadlessWebView.h \
    Libraries/LibWebView/Application.h Libraries/LibWebView/Settings.h
git diff --stat OLD NEW -- Meta/ladybird.py vcpkg.json Meta/CMake/vcpkg rust-toolchain.toml
```

- `bridge/View.cpp` subclasses `WebView::HeadlessWebView` and sets the `on_*` hooks of `ViewImplementation` (with
  `ViewAccessibility.cpp`, `ViewContextMenu.cpp`, `ViewInput.cpp`, `ViewPasskeys.cpp` and `ViewPermissions.cpp`), and
  `bridge/Engine.cpp` subclasses `WebView::Application`. Renamed hooks, changed signatures and new pure virtual
  functions there break the bridge first.
- `bridge/bridge.cmake` compiles some files of `UI/Qt/` that need no Qt into the bridge. A change to their interface,
  or a new use of Qt in them, breaks the bridge. `ExternalURLHandler.cpp` and `ExternalURLActivationToken.cpp` are
  compiled only on Linux, and `DefaultBrowserWindows.cpp`, `ExternalURLHandlerWindows.cpp` and
  `WindowsAssociations.cpp` only on Windows, so a macOS build does not show a break there.
  `ExternalURLActivationToken.cpp` uses Qt only under `LADYBIRD_HAS_WAYLAND_ACTIVATION`, which the bridge does not
  define.
- `bridge/TabHistories.cpp` inserts rows in the `Sessions` and `SessionTabs` tables, which the migrations in
  `UI/Qt/SessionStore.cpp` create. When `git diff OLD NEW -- UI/Qt/SessionStore.cpp` adds a required column to one of
  them, or changes one that is there, change the inserts to match. The bridge still builds without that, and then tabs
  come back without their histories.
- `history_page_received_message` and its helpers in `bridge/Places.cpp`, and `bridge/DownloadsPage.cpp`, repeat
  Ladybird's Qt pages, which the bridge can't compile. Run
  `git diff OLD NEW -- UI/Qt/HistoryPage.cpp UI/Qt/DownloadsPage.cpp`, and make the same changes in ours. The bridge
  still builds without them, and then `about:history` or `about:downloads` falls behind.
- `bridge/Engine.cpp` repeats the general filter lists with their descriptions (`GENERAL_FILTER_LISTS`), and changes some
  settings by their names in the settings file (`change_setting`), as Ladybird keeps the setters to its own settings
  page. Run `git diff OLD NEW -- Libraries/LibWebView/Rust/src/settings/content_blocker_lists.rs
  Libraries/LibWebView/Rust/src/settings/json.rs`, and make the same changes in ours. The bridge still builds without
  them, and then the welcome screen shows old lists, or a setting doesn't change.
- `script/build-ladybird` calls Ladybird's build tooling in `Meta/ladybird.py`: `find_main_ladybird_source_dir`,
  `configure_build_env`, `validate_cmake_version` and `build_main`, and the platform, vcpkg and dependency helpers.
  A change to their names or arguments breaks `mise run ladybird` before any compiling.
- A change to `vcpkg.json` or `Meta/CMake/vcpkg` rebuilds the dependencies it touches, and a change to
  `rust-toolchain.toml` installs another Rust toolchain. Both make the build longer.

## 5. Build Ladybird

Run `mise run ladybird`, not only `cargo build`: it updates vcpkg's dependencies, the Rust toolchain that Ladybird pins
and the CMake configuration, then builds Ladybird and the bridge. Give it a long timeout. A build after a small update
takes minutes; one after dependency changes or many commits can take an hour. Don't change the CMake version in
`mise.toml` to fix a build: that rebuilds every dependency.

When the bridge doesn't compile, fix it in `bridge/`, never in the submodule:

- Find how Ladybird's own UI adapted: `UI/Qt` uses the same `LibWebView` API. `git log -S'old_name' OLD..NEW` finds
  the commit that changed a name, and its diff to `UI/Qt` shows the new way.
- The bridge builds with Ladybird's warnings as errors, including `-Wmissing-designated-field-initializers`.
- If a fix changes the bridge's C interface (`bridge/lazybird_bridge.h`), change `crates/ladybird_sys/src/lib.rs` to
  match exactly, as AGENTS.md says.

Then build the shell with `mise run build`. A plain `cargo build` outside mise takes the default Rust toolchain, not
the one in `mise.toml`, and fails on dependencies that need a newer Rust.

## 6. Test

- `mise run fmt`, `mise run lint` and `mise run test`.
- `mise run test:e2e`, which runs the real engine: the part of the testing that an update to Ladybird needs most. The
  clipboard test needs text on the system clipboard.
- Run the browser, `mise run dev:copy`, and use it as a person would: load a few real sites, open a tab and a private
  window, use the site settings panel and the downloads window. Drive and capture it through the automation channel, as
  docs/testing.md describes, rather than by eye alone.
- Read the log for warnings Ladybird gives at startup. `bridge/Places.cpp` warns when the History database is from a
  newer Ladybird than the pin, which happens after moving the pin back: Ladybird migrates its databases forward only.
- Check each Ladybird issue in [docs/ladybird-notes.md](../../../docs/ladybird-notes.md), and tell the user which ones
  the update fixed. Do what the entry of a fixed issue says, and remove the entry.

## 7. Find what Lazybird should add

An update can bring engine features that Lazybird only gets when the shell does something. Find these gaps before you
commit. Don't fill them in the update's commit: step 9 fills each one in a commit of its own.

**New API the bridge doesn't use.** Look at every header the bridge includes from Ladybird, not only the ones that
broke the build. Find new `on_*` hooks, new public methods, new virtual functions, new settings and new files:

```sh
cd third_party/ladybird
git diff OLD NEW -- Libraries/LibWebView/ViewImplementation.h Libraries/LibWebView/Application.h \
    Libraries/LibWebView/Settings.h | grep '^+' | grep -oE '\bon_[a-z_]+' | sort -u |
    while read hook; do grep -rqw "$hook" ../../bridge || echo "unused: $hook"; done
git diff OLD NEW -- Libraries/LibWebView/*.h
git diff --stat --diff-filter=A OLD NEW -- Libraries/LibWebView Services
git diff OLD NEW -- UI/Qt
```

- A new hook or method that `UI/Qt` sets or calls is a feature that Ladybird's own browser shows. Lazybird very likely
  needs it too. `UI/Qt`'s diff shows how Ladybird uses it.
- For each unused hook, read the code in `LibWebView` that calls it, and say what a page gets while the bridge leaves
  it unset: refused, waiting forever, or nothing.
- A new setting in `Settings.h` may need a control in Lazybird's settings. A new `about:` page may need a way to open
  it. A new process in `Services` must go into the bundle (`script/bundle-macos`).

**New features in the commits.** A weekly release brings about 3,000 commits, so read them in two lists. OLD and NEW
can be on different release branches: `--cherry-pick --right-only OLD...NEW` leaves out the fixes that both have.

Read closely the commits in the parts that talk to a browser's interface, about 600 a week. Read every subject, and the
diff of each commit that could need the shell:

```sh
git log --no-merges --cherry-pick --right-only --format='%h %s' OLD...NEW -- \
    Libraries/LibWebView UI/Qt Services/Hub Libraries/LibWeb/WebExtensions
git diff --stat --diff-filter=A OLD NEW -- '*.idl'     # new Web APIs
```

Skim the subjects of the others, for the changelog and for a feature that the first list missed. This leaves out tests,
tooling and pure refactoring:

```sh
git log --no-merges --cherry-pick --right-only --format='%h %s' OLD...NEW -- . ':!Libraries/LibWebView' ':!UI/Qt' \
    ':!Services/Hub' ':!Libraries/LibWeb/WebExtensions' |
    grep -vE '^[0-9a-f]+ ([^:]*(Tests|Meta|CI|AK|LibGC|LibRegex|Documentation)[^:]*:|[^:]*: (Remove|Drop|Share|Port|Move|Rename|Split) )'
```

Decide for each feature if Lazybird must do something for it. Features that need the shell include:

- A new Web API that asks the user for something: a permission prompt, a picker, a dialog.
- A new item in Ladybird's context menus or menus, or a new keyboard shortcut in `UI/Qt`.
- New page or tab state that a browser shows: an icon, a badge, a progress, a color.
- New input or platform integration: a new kind of event to forward, clipboard formats, drag data, accessibility.
- New extension APIs that need a window, a button or a popup.

A feature inside the engine that needs nothing from the shell (CSS, layout, JavaScript, speed) is not a gap. Put it
in the changelog's user section only.

For each gap, write: what the feature is, the commit that added it, what users get without it, and what supporting it
would take in `bridge/` and in the shell.

**Our code that Ladybird could replace.** These parts look like copies of Ladybird's code, but each has a reason to
stay. Check whether the update removes a reason. If it does, list the part in the changelog, and offer to replace it in
a commit of its own:

| Part | Reason |
| --- | --- |
| `SpellCheckingMacOS.mm` | Ladybird's version calls AppKit on the engine's thread. In Lazybird, AppKit belongs to another thread. |
| `NotificationsMacOS.mm`, `MediaControlsMacOS.mm` | They already wrap Ladybird's classes, and only move calls between threads. |
| `ExternalURLHandlerMacOS.mm` | Ladybird's version answers on the main queue. The engine needs the answer on its own thread. |
| `session.rs` | Ladybird's `SessionStore` has no tab groups. |
| `updates.rs`, `sparkle.rs` | Ladybird's update check reads Ladybird's own release feed. |
| `find_in_page.js` | Ladybird finds plain text for us. The script adds whole words, regular expressions and scroll bar marks. |
| `DownloadHistory.cpp` | Ladybird's `DownloadStore` keeps only the downloads that it can resume. |
| `SystemColorsMacOS.mm`, `SystemPreferencesMacOS.mm` | Ladybird's readers would save almost no code. The accent color still needs our color conversion, and the other settings need our observer. If a scroll bar notification breaks, look at `ScrollbarPreferencesMac.mm`. |
| `Downloads::active_progress()` | Rust already has the list of downloads. A callback for Ladybird's `downloads_button_state()` would be more code than the function. |
| `Places::history_page_received_message`, `DownloadsPage.cpp` | Ladybird's `HistoryPage.cpp` and `DownloadsPage.cpp` need its Qt `Application` and its Hub process. Our downloads page also lists the downloads of earlier runs. Step 4 compares them. |

## 8. Commit

Commit the submodule with the bridge's fixes, so every commit builds. A fix that changes the bridge's C interface
also changes the shell, in `crates/lazybird/src/engine/`:

```sh
git add third_party/ladybird bridge crates/ladybird_sys crates/lazybird
git commit
```

Name what the pin moved to in the subject, as "Update Ladybird to 2026.51.1" or "Update Ladybird to master of
2026-12-17", and in the body the bridge changes the update needed and why. Update docs/building.md when the build
changed, and README.md when users will notice something new from Ladybird, such as a setting.

A new feature goes in the feature list of README.md as a name of a few words, with no explanation of how it works or
what it lacks:

- Yes: `Screen sharing`, `File drag and drop`
- No: `Screen sharing: the system picks the screen or window to share, and a red button on the tab stops it`
- No: `Drag files from another app onto a page's drop zone to upload them, or onto the new tab page to open them`

Others take the update with `git pull`, `git submodule update` and `mise run ladybird`.

## 9. Fill the gaps

Fill every gap that step 7 found, most important first, without asking first: running this skill is the request. Start
after the update's commit, and finish one gap, with its tests and its commit, before the next.

For each gap:

1. Confirm that it is real: see what a page or the user gets today, in the running browser where that is possible. If
   Lazybird already handles it, or shows the feature in its own way on purpose, it is not a gap.
2. Fill it in `bridge/` and in the shell, as AGENTS.md says, on macOS and on Linux. Use `UI/Qt` to see how Ladybird does
   it, but make it look and work like the rest of Lazybird.
3. Add tests: a UI test for what the shell shows or sends, and an end-to-end test for what only the real engine shows.
   Break the code by hand and watch them fail.
4. Run `mise run fmt`, `mise run check` and `mise run test:e2e`. For a change to the Linux side, also run
   `mise run test:linux`. When there is no Podman or Docker, say in the changelog that the Linux side was not run.
5. Commit it alone, with a subject that names what the user gets. Update README.md and docs/ as step 8 says. Leave
   changes in the checkout that are not yours out of the commit.

Leave a gap open, and go on to the next one, only when:

- filling it needs a decision that is the user's: a trade-off in privacy or security, or a new part of the interface
  that could reasonably go several ways. An obvious default is not such a decision: take it, and name it in the
  changelog.
- it needs something that Ladybird, GPUI or the system doesn't have yet, or an edit to `third_party/ladybird`.
- it is a project of its own, such as a new subsystem, rather than a feature that the shell passes on.
- it still fails its tests after a real attempt. Take its changes out again, so that every commit builds and passes.

**Write the open gaps down.** When gaps stay open for a decision, their size or a failure, write them to one file,
`plans/YYYY-MM-DD-ladybird-SHA-gaps.md`: today's date, and the first 11 characters of the new pin's commit, as in
`plans/2026-12-26-ladybird-5848155a27f-gaps.md`. Write no file when there are none. A gap that only waits on Ladybird,
GPUI or the system goes in the changelog, not in the file, as there is nothing to do for it yet. Git ignores `plans/`,
so don't commit the file. If it exists already, update it and keep what the user wrote in it.

Write it so that a new session can start from the file alone. Begin with the old and new pin, then give each gap a
section, most important first, with:

- **Feature**: what it is, Ladybird's commit, and what users get without it.
- **Why it is open**: decision, size or failure.
- **What it takes**: the files and functions to change in `bridge/` and in the shell, how `UI/Qt` does it, and the
  tests to add.
- For a decision, the question, the options with what each costs, and the one you recommend. For a project, its parts in
  an order where each can be committed alone. For a failure, what you tried, the exact error, and what you think causes
  it.

This is only for gaps. Code that Ladybird could replace (the table in step 7) is still only offered. Don't push.

## 10. Give the user a changelog

End by giving the user a changelog of the update, in the chat. Write it for a person who uses the browser and works on
it, not as a list of commits:

```sh
cd third_party/ladybird
git log --no-merges --format='%s' OLD..NEW | sed 's/:.*//' | tr '+' '\n' | sort | uniq -c | sort -rn   # by part
```

Take the changes from the two lists of step 7. For a weekly release, choose the ones that users feel most, and say that
the list is a selection.

- A heading with the old and new pin, what the pin moved to, and how many commits the update brings.
- **Lazybird changes**: what the bridge and the shell changed and what a user notices of it.
- **What users get from Ladybird**: the changes a user can see or feel, grouped (pages and rendering, speed and memory,
  extensions, privacy and downloads, media), each in a line. Leave out tests, CI, refactors and internal moves, and
  name a large internal change in one line only when users feel it, such as a new memory allocator.
- **Gaps filled**: each gap that step 9 filled: what the user can do now, Lazybird's commit and Ladybird's, any default
  you chose, and what was not tested. Leave this out when there is none.
- **Gaps left open**: each one with the feature, its commit, what users get without it, what supporting it would take,
  and why step 9 left it. Keep each to a few lines, and give the path of the file in `plans/` for the rest. Ask the user
  only for the decisions that these need. Leave this out when there is none.
- **Code to replace**: each part in step 7's table whose reason to stay is gone. Leave this out when there is none.
- **Still waiting on Ladybird**: the issues in docs/ladybird-notes.md that are still open, and the ones the update
  fixed.
