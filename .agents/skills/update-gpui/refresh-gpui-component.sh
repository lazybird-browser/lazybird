#!/bin/sh
set -e
version="$1"
crate="${2:-gpui-component}"
[ -n "$version" ] || { echo "usage: $0 <version> [gpui-component | gpui-base]" >&2; exit 2; }
cd "$(git rev-parse --show-toplevel)"
copy=third_party/$crate
old=$(awk -F'"' '/^version = / { print $2; exit }' "$copy/Cargo.toml")
work=$(mktemp -d)

fetch() {
    curl -sfL -A lazybird-update-gpui "https://static.crates.io/crates/$crate/$crate-$1.crate" |
        tar xz -C "$work"
}
fetch "$old"
fetch "$version"

mkdir -p "$work/lazybird" && cp -R "$copy/src" "$work/lazybird/src"
# diff exits with 1 when the trees differ. Here they always differ.
(cd "$work" && diff -ruN "$crate-$old/src" lazybird/src > changes.patch) || true
echo "Lazybird's changes to $crate $old: $(grep -c '^+++ ' "$work/changes.patch") files"
cp "$work/changes.patch" "$copy.patch"

grep -n -A3 "LAZYBIRD:" "$copy/Cargo.toml" > "$work/cargo-toml-changes.txt" || true

rm -rf "$copy"
cp -R "$work/$crate-$version" "$copy"
rm -f "$copy/Cargo.lock"
(cd "$copy" && patch -p1 --forward --batch -i "$work/changes.patch" < /dev/null) || echo "Some changes didn't apply: see the *.rej files"
echo
echo "Add these sections of the old Cargo.toml to $copy/Cargo.toml if the new release still needs them:"
cat "$work/cargo-toml-changes.txt"
echo
echo "The changes are kept in $copy.patch until you delete it."
rm -rf "$work"
