#!/bin/sh
# Replaces third_party/gpui-component with another release of gpui-component from crates.io, and applies Zanybird's
# changes to its source again: refresh-gpui-component.sh <version>.
#
# Zanybird's changes are taken as the difference between the copy's src/ and the release it came from. Changes that no
# longer apply are left in *.rej files next to their files. Cargo.toml is not patched: its `ZANYBIRD:` sections are
# printed, to add to the new Cargo.toml by hand.
set -e
version="$1"
[ -n "$version" ] || { echo "usage: $0 <version>" >&2; exit 2; }
cd "$(git rev-parse --show-toplevel)"
copy=third_party/gpui-component
old=$(awk -F'"' '/^version = / { print $2; exit }' "$copy/Cargo.toml")
work=$(mktemp -d)

fetch() {
    curl -sfL -A zanybird-update-gpui "https://static.crates.io/crates/gpui-component/gpui-component-$1.crate" |
        tar xz -C "$work"
}
fetch "$old"
fetch "$version"

mkdir -p "$work/zanybird" && cp -R "$copy/src" "$work/zanybird/src"
# NB: diff exits with 1 when the trees differ, which they do.
(cd "$work" && diff -ruN "gpui-component-$old/src" zanybird/src > changes.patch) || true
echo "Zanybird's changes to gpui-component $old: $(grep -c '^+++ ' "$work/changes.patch") files"
cp "$work/changes.patch" "$copy.patch"

grep -n -A3 "ZANYBIRD:" "$copy/Cargo.toml" > "$work/cargo-toml-changes.txt" || true

rm -rf "$copy"
cp -R "$work/gpui-component-$version" "$copy"
rm -f "$copy/Cargo.lock"
(cd "$copy" && patch -p1 --forward --batch -i "$work/changes.patch" < /dev/null) || echo "Some changes didn't apply: see the *.rej files"
echo
echo "Add these sections of the old Cargo.toml to $copy/Cargo.toml if the new release still needs them:"
cat "$work/cargo-toml-changes.txt"
echo
echo "The changes are kept in $copy.patch until you delete it."
rm -rf "$work"
