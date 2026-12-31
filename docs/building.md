# Building Lazybird

You need [mise](https://mise.jdx.dev). It installs Rust, Python, CMake, Ninja and the other build
tools from `mise.toml`.

- **macOS:** you also need Xcode 26 or newer.
- **Linux:** install the packages that Ladybird's
  [build instructions](../third_party/ladybird/Documentation/BuildInstructionsLadybird.md) list for
  your distribution, and GPUI's: on Fedora, `fontconfig-devel wayland-devel libxkbcommon-devel
  libxcb-devel libxkbcommon-x11-devel vulkan-loader`. The bridge also links GIO. Lazybird is tested
  on Fedora 45.
- **Windows:** you also need Visual Studio's C++ build tools with the Windows SDK, and LLVM, whose `clang-cl` must be on
  the `PATH`. The Windows build is new, and so far only GitHub's runner has made it. To run a build on
  another PC, take the artifact of `build-windows.yml`. The installer needs [Inno Setup](https://jrsoftware.org) 6.

Then:

```sh
mise install   # Also checks out the Ladybird submodule, the first time.
mise run dev   # Or: mise run dev https://ladybird.org
```

The first run builds Ladybird, which takes an hour or more and about 50 GB of disk. After that,
`cargo build` rebuilds the bridge whenever `bridge/` changes. Rebuild all of Ladybird, as after an
update, with `mise run ladybird`.

## Tasks

`mise tasks` lists them:

| Task             | What it does                                                        |
| ---------------- | ------------------------------------------------------------------- |
| `dev`            | Runs Lazybird, with any URLs to open                                |
| `dev:debug`      | Runs Lazybird, logging every event the engine reports               |
| `dev:copy`       | Like `dev:debug`, but paints copies of the frames (see below)       |
| `build`          | Builds Lazybird                                                     |
| `ladybird`       | Builds Ladybird and the bridge                                      |
| `bundle`         | Makes `target/release/Lazybird.app`, with Ladybird inside (macOS)   |
| `bundle:linux`   | Makes `target/release/Lazybird`, with Ladybird inside (Linux); `--appimage`, `--deb`, `--rpm` and `--tarball` also package it |
| `bundle:windows` | Makes `target/release/Lazybird`, with Ladybird inside (Windows); `--zip` and `--installer` also package it, and `--symbols` keeps its PDBs |
| `fmt`            | Formats the Rust and the bridge's C++                               |
| `lint`           | Checks formatting and runs Clippy                                   |
| `test`           | Runs the unit tests, the UI tests and the check of the bridge's bindings, which needs libclang (Xcode's, or Fedora's `clang`) |
| `test:e2e`       | Runs the end-to-end tests, which show the real browser's windows    |
| `test:linux`     | Builds and tests for Linux in a Fedora container                    |
| `deny`           | Checks the dependencies' advisories, sources and licenses (`deny.toml`) |
| `check`          | `lint`, `deny` and `test`, as before a commit                       |
| `website:dev`    | Runs the dev server of the website in `website/` (Astro, with pnpm) |
| `website:fmt`    | Formats the website with Prettier                                   |
| `website:check`  | Checks the website's formatting and types                           |
| `website:deploy` | Builds the website and deploys it to Cloudflare                     |

Screenshots and screen recordings show the pages blank on macOS, because the pages are remote layers
of another process. Use `dev:copy` when you need them to show.

`mise run test:linux` checks the Linux build from any machine with Podman or Docker. The first run
takes an hour or more; the container's volume keeps the build for later runs.
`script/test-linux --help` lists its options.

`mise run ladybird --preset Debug` builds Ladybird for debugging, in `Build/debug`. Point Lazybird
at it with `LAZYBIRD_LADYBIRD_BUILD_DIR`.

## Builds on GitHub

GitHub Actions builds `Lazybird.app` with `script/build-ladybird --portable`, which compiles for every Apple Silicon
Mac and not only the runner's CPU, and then `script/bundle-macos --unsigned`. A job of its own signs the app and makes
the disk image, with `script/bundle-macos --from` (`.github/actions/sign-macos`), so that the code of the dependencies
never runs where the keys are. With the Apple secrets, the app is signed with a Developer ID and notarized; without them,
it is signed ad hoc.
[release.md](release.md) has how to make the secrets and the update keys, and how to make a release.

For Linux, `build-linux.yml` builds in the Fedora container of `script/linux/Containerfile`, as `mise run test:linux`
does, and `script/bundle-linux` packages it for x86_64 as an AppImage, a .deb, an .rpm and a tarball, with appimagetool
and nfpm, which it downloads. They need a glibc at least as new as Fedora 45's; the release notes give its version, and
the .deb and .rpm depend on it.

Both builds run Clippy and the tests of `mise run test` before they package the app, and the Linux one checks the
formatting. A failure stops that platform's package. The end-to-end tests don't run there.

- `dependencies.yml` runs `cargo deny` each week, and when the dependencies change. The builds don't, so that a new
  advisory doesn't stop them.
- `pull-request.yml` builds a pull request that changes the code, for Linux only, and runs Clippy and the tests. It
  makes no packages. It starts from the nightly build's caches and saves none.
- `nightly.yml` builds `main` each night, when it has changed, and replaces the files of the `nightly` pre-release. Run
  `mise run nightly` to build what is pushed to `main` now. It needs the GitHub CLI, `gh`, signed in.
- `release.yml` runs when a tag such as `v2026.53.0` is pushed: the year, the week and the number of the release in
  it. The tag must match the version in `Cargo.toml`. It makes a draft release, which you publish by hand. Mark it as a
  pre-release to keep it from the updates.
- `build-windows.yml` builds Lazybird for x64 Windows, opens a page with it, tests the installer
  (`script/windows/test-installer`), and runs all the tests, the end-to-end ones too. Its artifacts `windows-build` and
  `windows-installer` have the build. `release.yml` publishes the installer, a zip and the symbols; `nightly.yml` calls it too, but
  publishes nothing for Windows yet.

### Updates

Release builds update from the latest release on GitHub, which a pre-release never is (`crates/lazybird/src/updates.rs`):

- **macOS:** `script/bundle-macos --updates` puts [Sparkle](https://sparkle-project.org) in the app, and `--appcast`
  makes the release's `appcast.xml`, which the app reads at `releases/latest/download/appcast.xml`. Sparkle checks the
  feed's and the disk image's EdDSA signatures.
- **Linux:** `script/bundle-linux --updates` writes `share/lazybird/update.json`, and the app asks GitHub's API for the
  latest release. An AppImage downloads the newer AppImage, checks its minisign signature, replaces itself and offers
  to restart. The other packages only show that a newer release is out.

- **Windows:** `script/bundle-windows --updates` writes the same file. A copy that the installer installed downloads the
  newer installer, checks its minisign signature, and offers to restart. The installer runs once the browser ended, also
  when the user only quits. A copy from the zip only shows that a newer release is out.

They need the update keys of [release.md](release.md); without them, the release builds have no updates, and the
workflows warn.

The nightly builds don't update. `--nightly` of the bundle scripts compiles the build time in, and the toolbar shows a
notice once the build is 14 days old.

The nightly builds keep ccache, sccache and vcpkg caches, so they only rebuild all of Ladybird after an update of it.
`prune-caches.yml` then deletes all but the newest of each. A release uses none of them, so that nothing an earlier build
left behind can end up in it, and takes hours.

## Environment variables

| Variable                      | What it does                                                     |
| ----------------------------- | ---------------------------------------------------------------- |
| `LAZYBIRD_PROFILE_DIR`        | Uses this profile instead of the default one                     |
| `LAZYBIRD_COPY_FRAMES=1`      | Paints copies of the pages' frames instead of the remote layers  |
| `LAZYBIRD_FRAME_TIMES=1`      | Logs how long copied frames take to show (see testing)           |
| `LAZYBIRD_LADYBIRD_ARGS`      | More options for the engine, as in `--devtools`; not in release builds |
| `LAZYBIRD_LADYBIRD_BUILD_DIR` | The Ladybird build to link, as `third_party/ladybird/Build/debug`|
| `LAZYBIRD_LADYBIRD_PRESET`    | The preset that `mise run ladybird` builds by default            |
| `LAZYBIRD_SKIP_BRIDGE_BUILD`  | Leaves the bridge as it is, instead of rebuilding it             |
| `LAZYBIRD_CONTAINER_ENGINE`   | `podman` or `docker`, for `mise run test:linux`                  |
| `LAZYBIRD_AUTOMATION_SOCKET`  | Opens the automation channel on this Unix socket (see testing); not in release builds |
| `LAZYBIRD_SYSTEM_NOTIFICATIONS=1` | With the automation channel, shows notifications on the desktop instead of keeping them for a test |
| `LAZYBIRD_RESTORE_SESSION=1`  | Reopens the last session, as after an update, whatever the settings say |
| `RUST_LOG=lazybird=debug`     | Logs every event the engine reports, of private windows only the names |
| `LAZYBIRD_COMMIT`             | The commit in Copy System Info, which the bundle scripts set     |
| `LAZYBIRD_NIGHTLY_BUILT_AT`   | When a nightly was built, which the bundle scripts set with `--nightly` |
| `LAZYBIRD_SIGN_IDENTITY`      | The identity `script/bundle-macos` signs with, in place of ad hoc |
| `LAZYBIRD_NOTARY_PROFILE`     | The notarization credentials in the Keychain for it; CI sets `LAZYBIRD_NOTARY_APPLE_ID` and `LAZYBIRD_NOTARY_PASSWORD` |
| `LAZYBIRD_SPARKLE_PUBLIC_KEY` | Sparkle's key, for `script/bundle-macos --updates` (release.md)  |
| `LAZYBIRD_SPARKLE_PRIVATE_KEY` | The key that signs the feed, in place of the one in the Keychain |
| `LAZYBIRD_UPDATE_PUBLIC_KEY`  | The update key, for `--updates` of `script/bundle-linux` and `script/bundle-windows` |

Set these in `.env`, which mise loads and Git ignores; `.env.example` lists the ones for signing.

## Updating dependencies

Ladybird is pinned to one commit, and GPUI to one revision. The `update-ladybird` and `update-gpui`
skills in `.agents/skills/` describe how to update them.
