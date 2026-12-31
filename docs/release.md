# Releasing Lazybird

A release is a GitHub release whose tag is `v` and the version: the year, the week and the number of the release in
that week, from 0, as `v2026.53.0`, `v2026.53.1`, `v2027.1.0`. The week is the ISO week, which starts on Monday, and the
year is the one that the week belongs to: January 1, 2027 is in week 53 of 2026. `date +%G.%V` prints both. Write the
week without a leading zero. The installed apps update to the latest release, and a pre-release is never the latest.

The keys are made once. The release workflow (`.github/workflows/release.yml`) builds a release when a tag is pushed;
[a release can also be built on a Mac](#build-a-release-on-a-mac).

## The keys

Run these in a terminal, never in a chat or an issue. Commands that end in `gh secret set` read the secret from a file
or standard input, so it is not in the shell's history.

```sh
repo=lazybird-browser/lazybird
```

The secrets are in two [environments](https://github.com/lazybird-browser/lazybird/settings/environments), which only
the signing jobs use. No secret belongs to the whole repository, where any workflow on any branch could read it.

- `nightly` has the four Apple secrets, and only workflows on `main` can use it.
- `release` has all six, and only workflows on a `v*` tag can use it, after you approve the run.

```sh
gh api -X PUT repos/$repo/environments/nightly --input - <<'EOF'
{ "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true } }
EOF
gh api -X POST repos/$repo/environments/nightly/deployment-branch-policies -f name=main -f type=branch

gh api -X PUT repos/$repo/environments/release --input - <<EOF
{
  "reviewers": [{ "type": "User", "id": $(gh api user -q .id) }],
  "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true }
}
EOF
gh api -X POST repos/$repo/environments/release/deployment-branch-policies -f name='v*' -f type=tag
```

| Name                          | Kind     | What it is for                                                        |
| ----------------------------- | -------- | --------------------------------------------------------------------- |
| `MACOS_CERTIFICATE_P12`       | Secret   | The Developer ID Application certificate and its key, as base64       |
| `MACOS_CERTIFICATE_PASSWORD`  | Secret   | The password of that `.p12`                                           |
| `NOTARY_APPLE_ID`             | Secret   | The Apple ID that notarizes                                           |
| `NOTARY_PASSWORD`             | Secret   | An app-specific password of that Apple ID                             |
| `LAZYBIRD_SPARKLE_PUBLIC_KEY` | Variable | The key that the macOS app checks its updates with                    |
| `SPARKLE_PRIVATE_KEY`         | Secret   | The key that signs the macOS updates                                  |
| `LAZYBIRD_UPDATE_PUBLIC_KEY`  | Variable | The key that a newer AppImage or Windows installer is checked with    |
| `LAZYBIRD_UPDATE_SECRET_KEY`  | Secret   | The key that signs the AppImages, the installers and the checksums    |

Without the Apple secrets, the app is signed ad hoc and macOS refuses to open it at first. Without the update keys, the
builds have no updates, and the workflow warns.

Keep a copy of each private key in a password manager. If a private key is lost, the copies already installed can't
update anymore: their users must download the next release by hand.

### Developer ID certificate

1. In [Certificates, IDs & Profiles](https://developer.apple.com/account/resources/certificates/list), make a
   **Developer ID Application** certificate, and open it, which adds it to the login Keychain.
2. In Keychain Access, under **My Certificates**, export "Developer ID Application: …" as `developer-id.p12`, with a
   password.
3. Give both to GitHub:

   ```sh
   for env in nightly release; do
     base64 -i developer-id.p12 | gh secret set MACOS_CERTIFICATE_P12 --repo $repo --env $env
     gh secret set MACOS_CERTIFICATE_PASSWORD --repo $repo --env $env   # Asks for the password.
   done
   rm developer-id.p12
   ```

### Notarization

1. At [account.apple.com](https://account.apple.com), under **Sign-In and Security**, make an app-specific password.
2. Give GitHub the Apple ID and the password:

   ```sh
   for env in nightly release; do
     gh secret set NOTARY_APPLE_ID --repo $repo --env $env    # Asks for the Apple ID.
     gh secret set NOTARY_PASSWORD --repo $repo --env $env    # Asks for the app-specific password.
   done
   ```

3. For builds on this Mac, keep them in the Keychain, under the name that `LAZYBIRD_NOTARY_PROFILE` has in `.env`:

   ```sh
   xcrun notarytool store-credentials lazybird --apple-id <the Apple ID> --team-id <the team ID>   # Asks for the password.
   ```

### Sparkle's keys (macOS updates)

Sparkle's `generate_keys` makes the key pair and keeps the private key in the login Keychain, under the account
`lazybird`, apart from other apps' Sparkle keys.

```sh
sparkle=$(mktemp -d)
curl -fsSL https://github.com/sparkle-project/Sparkle/releases/download/2.10.1/Sparkle-2.10.1.tar.xz \
  | tar -xJ -C "$sparkle" bin

"$sparkle/bin/generate_keys" --account lazybird
gh variable set LAZYBIRD_SPARKLE_PUBLIC_KEY --repo $repo --body "$("$sparkle/bin/generate_keys" --account lazybird -p)"

"$sparkle/bin/generate_keys" --account lazybird -x "$sparkle/private-key"
gh secret set SPARKLE_PRIVATE_KEY --repo $repo --env release < "$sparkle/private-key"
rm -r "$sparkle"
```

The Keychain keeps the private key; `generate_keys --account lazybird -x <file>` exports it again.

### minisign keys (Linux and Windows updates)

The key has no password, so that the workflow can sign with it. `-E` makes an Ed25519 key: the minisign that the workflow
installs can't sign with the kind that minisign 2 makes by default.

```sh
brew install minisign
keys=$(mktemp -d)
minisign -G -E -W -p "$keys/lazybird-update.pub" -s "$keys/lazybird-update.key"

gh variable set LAZYBIRD_UPDATE_PUBLIC_KEY --repo $repo --body "$(sed -n 2p "$keys/lazybird-update.pub")"
gh secret set LAZYBIRD_UPDATE_SECRET_KEY --repo $repo --env release < "$keys/lazybird-update.key"
```

Save `lazybird-update.key` in the password manager, or in `~/.minisign/` to sign AppImages on this machine, and remove
the folder: `rm -r "$keys"`.

### Check

```sh
gh variable list --repo $repo
gh secret list --repo $repo --env nightly
gh secret list --repo $repo --env release
gh secret list --repo $repo                  # Should list none.
```

### For builds on a Mac

`.env` holds what `script/bundle-macos` needs, as `.env.example` shows: the signing identity, the name of the notary's
credentials in the Keychain, and Sparkle's public key. Passwords and private keys stay out of it, since every task that
mise runs gets what it holds. The script signs with Sparkle's key in the Keychain.

```sh
LAZYBIRD_SPARKLE_PUBLIC_KEY=<the output of generate_keys --account lazybird -p>
```

## Make a release

1. Set the version in the root `Cargo.toml`, and commit it, with `Cargo.lock`:

   ```sh
   version=2026.53.0
   sed -i '' "s/^version = \".*\"/version = \"$version\"/" Cargo.toml
   cargo check
   git commit -am "Release $version"
   git push
   ```

2. Tag the commit and push the tag, which starts the release workflow:

   ```sh
   git tag v$version
   git push origin v$version
   gh run watch --repo $repo "$(gh run list --repo $repo --workflow release.yml --limit 1 --json databaseId --jq '.[0].databaseId')"
   ```

3. When the three builds are done, the run waits for you to approve its signing jobs: open it with
   `gh run view --repo $repo --web`, and choose **Review deployments**.

4. The workflow makes a draft release with the disk image, `appcast.xml`, the Linux packages, the Windows
   installer, zip and symbols, `SHA256SUMS` and `SHA256SUMS-windows`, and the `.minisig` signatures. [Check it](#check-a-download), then publish it:

   ```sh
   gh release view v$version --repo $repo
   gh release edit v$version --repo $repo --draft=false                 # A release
   gh release edit v$version --repo $repo --draft=false --prerelease    # A pre-release
   ```

A pre-release goes only to those who download it. To give it to everyone later, make it the latest:
`gh release edit v$version --repo $repo --prerelease=false --latest`.

## Check a download

GitHub signs an attestation of each file that the release and nightly workflows publish. This checks that the file came
from a workflow of this repository. A file built and uploaded by hand has none.

```sh
gh attestation verify Lazybird-$version-linux-x86_64.deb --repo $repo
```

Without the GitHub CLI, check the Linux packages of a release with minisign and `SHA256SUMS`, and the Windows files
with `SHA256SUMS-windows` in the same way. The nightly build's
`SHA256SUMS` is not signed.

```sh
minisign -V -P RWTqq/Vz82eceOJt+7z0/WfzLVA28JvMWqzLwu9ESYj7fppbpyLWD+1I -m SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
```

## Read a crash report from Windows

A report from Windows names each binary by a build ID, and has only addresses. `Lazybird-<version>-symbols.zip` of the same
release has a folder for each build ID. With LLVM's tools, this prints the function and the line of an address:

```sh
llvm-symbolizer --obj=<build ID>/<binary> --relative-address <address>
```

## Build a release on a Mac

The macOS release can be built here, and the Linux one in the container of `mise run test:linux`. Either can make the
release; the other uploads to it.

### macOS

The name of the disk image is part of the address that the feed gives Sparkle, so it is named before the build.

```sh
version=2026.53.0
dmg=Lazybird-$version-macos-arm64.dmg

script/bundle-macos --dmg --updates $repo \
  --appcast https://github.com/$repo/releases/download/v$version/$dmg
mv target/release/Lazybird.dmg target/release/$dmg
```

Open the app in the disk image before giving it out. Then make the draft release, or add to it:

```sh
gh release create v$version --repo $repo --draft --verify-tag --title "Lazybird v$version" --generate-notes \
  target/release/$dmg target/release/appcast.xml
# Or, when the release exists:
gh release upload v$version --repo $repo target/release/$dmg target/release/appcast.xml
```

Each release needs its `appcast.xml`: the app reads the one of the latest release.

### Linux

This needs Docker or Podman (`docker` below; `podman` takes the same commands). The container keeps its build in the
volume `lazybird-linux`, and its first build of Ladybird takes an hour or more.

```sh
script/test-linux --shell
# In the container:
mise run ladybird
LAZYBIRD_UPDATE_PUBLIC_KEY=<the public key> \
  script/bundle-linux --appimage --deb --rpm --tarball --updates lazybird-browser/lazybird
exit
```

Copy the packages out of the volume, with their names, and sign the AppImage with its own name, which the AppImage
checks:

```sh
name=Lazybird-$version-linux-x86_64
mkdir -p dist
docker run --rm -v lazybird-linux:/work -v "$PWD/dist:/out" lazybird-linux sh -c "
  cd /work/lazybird/target/release &&
  cp Lazybird.AppImage /out/$name.AppImage && cp lazybird.deb /out/$name.deb &&
  cp lazybird.rpm /out/$name.rpm && cp Lazybird.tar.gz /out/$name.tar.gz"
(cd dist && shasum -a 256 $name.* > SHA256SUMS)
minisign -S -s ~/.minisign/lazybird-update.key -m dist/$name.AppImage -t $name.AppImage
minisign -S -s ~/.minisign/lazybird-update.key -m dist/SHA256SUMS -t "SHA256SUMS of v$version"

gh release upload v$version --repo $repo dist/*
rm -r dist
```

A tag pushed for a release built here starts the release workflow too, which makes its own draft. Delete that draft, or
cancel the run: `gh run cancel <run> --repo $repo`.
