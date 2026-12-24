# Building Lazybird

You need [mise](https://mise.jdx.dev). It installs Rust, Python, CMake, Ninja and the other build
tools from `mise.toml`.

- **macOS:** you also need Xcode 26 or newer.
- **Linux:** install the packages that Ladybird's
  [build instructions](../third_party/ladybird/Documentation/BuildInstructionsLadybird.md) list for
  your distribution, and GPUI's: on Fedora, `fontconfig-devel wayland-devel libxkbcommon-devel
  libxcb-devel libxkbcommon-x11-devel vulkan-loader`. The bridge also links GIO. Lazybird is tested
  on Fedora 45.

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
| `fmt`            | Formats the Rust and the bridge's C++                               |
| `lint`           | Checks formatting and runs Clippy                                   |
| `test`           | Runs the unit tests and the UI tests                                |
| `test:e2e`       | Runs the end-to-end tests, which show the real browser's windows    |
| `test:linux`     | Builds and tests for Linux in a Fedora container                    |
| `check`          | `lint` and `test`, as before a commit                               |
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

## Nightly and release builds

GitHub Actions builds `Lazybird.app` with `script/build-ladybird --portable`, which compiles for every Apple Silicon
Mac and not only the runner's CPU, and then `script/bundle-macos --dmg`, and gives out the disk image. With these
repository secrets, the app is signed with a Developer ID and notarized; without them, it is signed ad hoc:

| Secret                       | What it holds                                                         |
| ---------------------------- | --------------------------------------------------------------------- |
| `MACOS_CERTIFICATE_P12`      | The Developer ID Application certificate and its key, as base64       |
| `MACOS_CERTIFICATE_PASSWORD` | The password of that `.p12` file                                      |
| `NOTARY_APPLE_ID`            | The Apple ID to notarize with                                         |
| `NOTARY_PASSWORD`            | An app-specific password of that Apple ID                             |


For Linux, `build-linux.yml` builds in the Fedora container of `script/linux/Containerfile`, as `mise run test:linux`
does, and `script/bundle-linux` packages it for x86_64 as an AppImage, a .deb, an .rpm and a tarball, with appimagetool
and nfpm, which it downloads. They need a glibc at least as new as Fedora 45's; the release notes give its version, and
the .deb and .rpm depend on it.

- `nightly.yml` builds `main` each night, when it has changed, and replaces the files of the `nightly` pre-release. Run
  it by hand from the Actions tab to build now.
- `release.yml` runs when a tag such as `v2026.12.0` is pushed: the year, the month and the number of the release in
  it. The tag must match the version in `Cargo.toml`. It makes a draft release, which you publish by hand. Mark it as a
  pre-release to keep it from the updates.

### Updates

Release builds update from the latest release on GitHub, which a pre-release never is (`crates/lazybird/src/updates.rs`):

- **macOS:** `script/bundle-macos --updates` puts [Sparkle](https://sparkle-project.org) in the app, and `--appcast`
  makes the release's `appcast.xml`, which the app reads at `releases/latest/download/appcast.xml`. Sparkle checks the
  feed's and the disk image's EdDSA signatures.
- **Linux:** `script/bundle-linux --updates` writes `share/lazybird/update.json`, and the app asks GitHub's API for the
  latest release. An AppImage downloads the newer AppImage, checks its minisign signature, replaces itself and offers
  to restart. The other packages only show that a newer release is out.

They need these keys, made once and kept:

| Name                          | Kind     | What it holds                                                      |
| ----------------------------- | -------- | ------------------------------------------------------------------ |
| `LAZYBIRD_SPARKLE_PUBLIC_KEY` | Variable | Sparkle's public key, from `generate_keys -p`                      |
| `SPARKLE_PRIVATE_KEY`         | Secret   | Sparkle's secret key, from `generate_keys -x`                      |
| `LAZYBIRD_UPDATE_PUBLIC_KEY`  | Variable | The minisign public key, the second line of `minisign.pub`         |
| `LAZYBIRD_UPDATE_SECRET_KEY`  | Secret   | The minisign secret key, made without a password (`minisign -G -W`) |

`generate_keys` is in the `bin` folder of [Sparkle's release](https://github.com/sparkle-project/Sparkle/releases).
Without the keys, the release builds have no updates, and the workflows warn. A lost secret key means the releases
already given out can't update anymore.

The builds keep ccache, sccache and vcpkg caches, so they only rebuild all of Ladybird after an update of it.

## Environment variables

| Variable                      | What it does                                                     |
| ----------------------------- | ---------------------------------------------------------------- |
| `LAZYBIRD_PROFILE_DIR`        | Uses this profile instead of the default one                     |
| `LAZYBIRD_COPY_FRAMES=1`      | Paints copies of the pages' frames instead of the remote layers  |
| `LAZYBIRD_LADYBIRD_ARGS`      | More options for the engine, as in `--devtools`                  |
| `LAZYBIRD_LADYBIRD_BUILD_DIR` | The Ladybird build to link, as `third_party/ladybird/Build/debug`|
| `LAZYBIRD_LADYBIRD_PRESET`    | The preset that `mise run ladybird` builds by default            |
| `LAZYBIRD_SKIP_BRIDGE_BUILD`  | Leaves the bridge as it is, instead of rebuilding it             |
| `LAZYBIRD_CONTAINER_ENGINE`   | `podman` or `docker`, for `mise run test:linux`                  |
| `LAZYBIRD_AUTOMATION_SOCKET`  | Opens the automation channel on this Unix socket (see testing)   |
| `LAZYBIRD_RESTORE_SESSION=1`  | Reopens the last session, as after an update, whatever the settings say |
| `RUST_LOG=lazybird=debug`     | Logs every event the engine reports                              |
| `LAZYBIRD_SIGN_IDENTITY`      | The identity `script/bundle-macos` signs with, in place of ad hoc |
| `LAZYBIRD_NOTARY_*`           | Notarization credentials for it; `script/bundle-macos --help`    |

Set these in `.env`, which mise loads and Git ignores; `.env.example` lists the ones for signing.

## Updating dependencies

Ladybird is pinned to one commit, and GPUI to one revision. The `update-ladybird` and `update-gpui`
skills in `.agents/skills/` describe how to update them.
