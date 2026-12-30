#!/usr/bin/env bash
# Run every host unit test suite and report all failures at the end.
# The suites do not depend on each other, so they run side by side.
cd "$(dirname "$0")/.." || exit 1
logs=$(mktemp -d) || exit 1
trap 'rm -rf "$logs"' EXIT
names=()
pids=()
start() {
    local name=$1
    shift
    "$@" > "$logs/${#names[@]}" 2>&1 &
    pids+=($!)
    names+=("$name")
}
for makefile in test/*/Makefile; do
    # -B: a binary left by another system (macOS, container) looks up to date.
    start "${makefile%/Makefile}" make -B -C "${makefile%/Makefile}" run
done
for script in test/safety/*.py test/update/*.py; do
    start "$script" python3 "$script"
done
start "characters of the menu fonts" python3 utilities/font/menu_fonts.py --check
failed=()
for i in "${!names[@]}"; do
    wait "${pids[$i]}" || failed+=("${names[$i]}")
    echo "== ${names[$i]}"
    cat "$logs/$i"
done
if (( ${#failed[@]} )); then
    printf 'FAILED: %s\n' "${failed[@]}"
    exit 1
fi
echo "All ${#names[@]} suites passed"
