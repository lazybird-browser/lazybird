#!/bin/sh
set -e
cd "$(git rev-parse --show-toplevel)/third_party/ladybird"
GIT_TERMINAL_PROMPT=0 git fetch -q --tags origin master '+refs/heads/release/*:refs/remotes/origin/release/*'

pin=$(git rev-parse HEAD)
release=$(git tag --list '20[0-9][0-9].*' --sort=-version:refname | head -1)
echo "Pinned:         $(git log -1 --format='%h %cd %s' --date=short "$pin")"
pinned_tag=$(git tag --points-at "$pin" | head -1)
[ -n "$pinned_tag" ] && echo "                which is the release $pinned_tag"
echo "Newest release: $release, $(git log -1 --format='%h %cd' --date=short "$release")"
newest_branch=$(git for-each-ref --format='%(refname:lstrip=4)' --sort=-version:refname 'refs/remotes/origin/release/20[0-9][0-9].*' | head -1)
candidate=
if [ -n "$newest_branch" ] && [ -z "$(git tag --list "$newest_branch.*")" ]; then
    candidate=origin/release/$newest_branch
    echo "Next release:   $newest_branch, not tagged yet, $(git log -1 --format='%h %cd' --date=short "$candidate")"
fi
echo "master:         $(git log -1 --format='%h %cd' --date=short origin/master)"
echo

# Keep this list in step with the parts of Ladybird that the bridge and the build script use.
paths="Libraries/LibWebView Libraries/LibWebCommon Meta/ladybird.py Meta/CMake vcpkg.json rust-toolchain.toml"
for target in "$release" $candidate origin/master; do
    ahead=$(git rev-list --count "$pin..$target")
    behind=$(git rev-list --count "$target..$pin")
    touching=$(git rev-list --count "$pin..$target" -- $paths)
    echo "$target: $ahead commits the pin lacks ($touching in what the bridge uses), $behind the pin has that it lacks"
done
echo
for target in "$release" origin/master; do
    echo "Changes that rebuild Ladybird's dependencies (vcpkg) or its Rust toolchain on the way to $target:"
    git diff --stat "$pin" "$target" -- vcpkg.json Meta/CMake/vcpkg rust-toolchain.toml | tail -1
done
