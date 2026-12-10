#!/bin/sh
# Says where GPUI and gpui-component are pinned, against GPUI's main branch and the newest releases of gpui-component
# and the gpui-kit crates it comes with. Run it from anywhere in the Zanybird checkout.
set -e
cd "$(git rev-parse --show-toplevel)"

pin=$(grep -o 'zed-industries/gpui", rev = "[0-9a-f]*"' Cargo.toml | head -1 | grep -o '[0-9a-f]\{40\}')
revs=$(grep -o 'zed-industries/gpui", rev = "[0-9a-f]*"' Cargo.toml | grep -o '[0-9a-f]\{40\}' | sort -u | wc -l | tr -d ' ')
main=$(GIT_TERMINAL_PROMPT=0 git ls-remote https://github.com/zed-industries/gpui refs/heads/main | cut -f1)
echo "GPUI pinned:    $pin"
[ "$revs" = 1 ] || echo "                NOTE: Cargo.toml pins $revs different GPUI revisions; they must all be the same"
echo "GPUI main:      $main"
[ "$pin" = "$main" ] && echo "                The pin is GPUI's main."
for checkout in ../gpui; do
    if [ -d "$checkout/.git" ] && git -C "$checkout" cat-file -e "$main" 2>/dev/null && git -C "$checkout" cat-file -e "$pin" 2>/dev/null; then
        echo "                main is $(git -C "$checkout" rev-list --count "$pin..$main") commits ahead (counted in $checkout)"
    fi
done
echo

newest() {
    curl -s -A zanybird-update-gpui "https://crates.io/api/v1/crates/$1" |
        python3 -c "import json,sys; c=json.load(sys.stdin)['crate']; print(c['max_stable_version'], c['updated_at'][:10])"
}
locked() {
    awk -v name="$1" '$0 == "name = \"" name "\"" { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock
}
for crate in gpui-component gpui-base gpui-kit-assets gpui-component-macros; do
    printf "%-22s in use %-8s newest %s\n" "$crate" "$(locked "$crate")" "$(newest "$crate")"
done
copy=$(awk -F'"' '/^version = / { print $2; exit }' third_party/gpui-component/Cargo.toml)
echo
echo "third_party/gpui-component is gpui-component $copy, with these changes of Zanybird's:"
grep -rn "ZANYBIRD:" third_party/gpui-component --include=*.rs --include=*.toml | sed 's/^/  /'
