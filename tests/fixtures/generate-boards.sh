#!/usr/bin/env bash
# Generate the two synthetic boards used by tests/boards.rs, shaped like the
# real project files reviewed for 0.14.0 (docs/REVIEW-0.14.0.md):
#
#   board-tracker.json — an agent-maintained tracker: a deep concept tree,
#     120 tasks, every task with a description (most citing a date), mostly
#     done, few dependencies, a few due dates, no estimates.
#   board-small.json — a small planning board: 34 tasks, dependency chains,
#     due dates, one task with an estimate.
#
# Deterministic (fixed seed, fixed dates), so a rerun reproduces the files
# byte for byte. Usage: ./generate-boards.sh [path-to-mindtask-binary]
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$DIR/../.." && pwd)"
if [ $# -ge 1 ]; then
    MT="$1"
else
    cargo build --quiet --manifest-path "$REPO/Cargo.toml"
    MT="$REPO/target/debug/mindtask"
fi
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# A fixed LCG in this shell: $RANDOM is reseeded in every subshell.
seed=42
pick() { seed=$(( (seed * 1103515245 + 12345) % 2147483648 )); R=$(( (seed >> 16) % $1 )); }

# --- board-tracker -----------------------------------------------------------
F="$WORK/tracker.json"
"$MT" -f "$F" init --timezone Europe/Zurich >/dev/null
areas=("Knowledge stack" "Homelab" "Published crates" "Agents" "Finance")
c=0
for a in "${areas[@]}"; do
    "$MT" -f "$F" concept add "$a" --description "Top-level area: $a." >/dev/null
    c=$((c + 1)); top=$c
    for s in 1 2 3; do
        "$MT" -f "$F" concept add "$a / part $s" --parent "$top" \
            --description "Sub-area $s of $a, with its own tasks." >/dev/null
        c=$((c + 1)); mid=$c
        for l in 1 2; do
            "$MT" -f "$F" concept add "$a / part $s.$l" --parent "$mid" >/dev/null
            c=$((c + 1))
        done
    done
done
for t in $(seq 1 120); do
    day=$(printf '%02d' $(( (t % 28) + 1 )))
    month=$(printf '%02d' $(( (t % 11) + 1 )))
    if [ $((t % 10)) -lt 7 ]; then
        desc="Done 2026-$month-$day: step $t of the rollout | verified on the workstation; see notes in the README. Follow-up: <none>."
    else
        desc="Open question for step $t — waiting on a decision; no date yet. Paths: docs/plan-$t.md, \`just gate\`."
    fi
    pick "$c"; concept=$((R + 1))
    "$MT" -f "$F" task add "Tracker task $t" --description "$desc" --concept "$concept" >/dev/null
    pick 10; r=$R
    if [ "$r" -lt 7 ]; then "$MT" -f "$F" task state "$t" done >/dev/null
    elif [ "$r" -lt 8 ]; then "$MT" -f "$F" task state "$t" in_progress >/dev/null
    fi
    if [ $((t % 17)) -eq 0 ]; then
        "$MT" -f "$F" task due "$t" "2026-$month-${day}T17:00" >/dev/null
    fi
    if [ "$t" -gt 5 ] && [ $((t % 9)) -eq 0 ]; then
        "$MT" -f "$F" depend add "$t" $((t - 3)) >/dev/null
    fi
done
"$MT" -f "$F" validate >/dev/null
cp "$F" "$DIR/board-tracker.json"

# --- board-small -------------------------------------------------------------
F="$WORK/small.json"
"$MT" -f "$F" init --timezone America/New_York >/dev/null
for n in "Product" "Product / API" "Product / UI" "Operations" "Operations / Deploy" "Research"; do
    case "$n" in
        */*) parent=$([ "${n%% /*}" = Product ] && echo 1 || echo 4)
             "$MT" -f "$F" concept add "$n" --parent "$parent" >/dev/null ;;
        *)   "$MT" -f "$F" concept add "$n" --description "Area $n" >/dev/null ;;
    esac
done
for t in $(seq 1 34); do
    concept=$(( (t % 6) + 1 ))
    "$MT" -f "$F" task add "Plan step $t" --concept "$concept" \
        --description "Step $t of the plan." >/dev/null
    # Three chains of dependencies.
    if [ "$t" -gt 3 ]; then "$MT" -f "$F" depend add "$t" $((t - 3)) >/dev/null; fi
    if [ $((t % 5)) -eq 0 ]; then
        "$MT" -f "$F" task due "$t" "2026-12-$(printf '%02d' "$t")" >/dev/null 2>&1 \
            || "$MT" -f "$F" task due "$t" "2027-01-$(printf '%02d' $((t - 30)))" >/dev/null
    fi
    if [ "$t" -le 8 ]; then "$MT" -f "$F" task state "$t" done >/dev/null; fi
done
"$MT" -f "$F" task edit 12 --duration 3 >/dev/null
"$MT" -f "$F" validate >/dev/null
cp "$F" "$DIR/board-small.json"

echo "wrote board-tracker.json and board-small.json to $DIR"
