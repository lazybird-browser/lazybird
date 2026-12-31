#!/bin/sh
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
    curl -s -A lazybird-update-gpui "https://crates.io/api/v1/crates/$1" |
        python3 -c "import json,sys; c=json.load(sys.stdin)['crate']; print(c['max_stable_version'], c['updated_at'][:10])"
}

release=$(newest gpui | cut -d' ' -f1)
echo "GPUI release:   $release (newest on crates.io)"
echo "                Fixes that keep Lazybird on GPUI's main, and whether v$release has them:"
grep -v '^#' .agents/skills/update-gpui/main-only-fixes.txt | while read -r commit title; do
    status=$(curl -s -A lazybird-update-gpui "https://api.github.com/repos/zed-industries/gpui/compare/v$release...$commit" |
        python3 -c "import json,sys; print(json.load(sys.stdin).get('status', 'unknown'))")
    case $status in
        behind | identical) has=yes ;;
        ahead | diverged) has=no ;;
        *) has="unknown ($status)" ;;
    esac
    printf "                  %-3s %s %s\n" "$has" "$commit" "$title"
done
echo "                GPUI pull request that Lazybird waits for (see \"Accessibility of long pages\" in SKILL.md):"
curl -s -A lazybird-update-gpui https://api.github.com/repos/zed-industries/gpui/pulls/1013 | python3 -c "
import json, sys
pr = json.load(sys.stdin)
if pr.get('merged_at'):
    state = 'MERGED ' + pr['merged_at'][:10] + ' as ' + pr['merge_commit_sha'][:8]
else:
    state = pr.get('state', 'unknown (' + pr.get('message', 'no answer') + ')')
print('                  #1013', state + ':', pr.get('title', ''))
"
component=$(newest gpui-component | cut -d' ' -f1)
target=$(curl -s -A lazybird-update-gpui "https://crates.io/api/v1/crates/gpui-component/$component/dependencies" |
    python3 -c "import json,sys; print(next((d['req'] for d in json.load(sys.stdin)['dependencies'] if d['crate_id'] == 'gpui'), 'none'))")
echo "                gpui-component $component is written against gpui $target"
echo
locked() {
    awk -v name="$1" '$0 == "name = \"" name "\"" { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock
}
for crate in gpui-component gpui-base gpui-kit-assets gpui-component-macros; do
    printf "%-22s in use %-8s newest %s\n" "$crate" "$(locked "$crate")" "$(newest "$crate")"
done
for crate in gpui-component gpui-base; do
    copy=$(awk -F'"' '/^version = / { print $2; exit }' "third_party/$crate/Cargo.toml")
    echo
    echo "third_party/$crate is $crate $copy, with these changes of Lazybird's:"
    grep -rn "LAZYBIRD:" "third_party/$crate" --include=*.rs --include=*.toml | sed 's/^/  /'
done
