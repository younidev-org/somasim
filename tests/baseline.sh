#!/usr/bin/env bash
# Verify exact replay from the release CLI using the authored Soma workloads.
set -euo pipefail
export LC_ALL=C

cli="$(realpath "${1:-target/release/somasim}")"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

check() {
    local name="$1" model="$2" condition="$3"
    local trial run
    for trial in first replay; do
        run="$work/$name-$trial"
        "$cli" run "$repo/$model" "$run" --condition "$condition" --threads 1
        (
            cd "$run"
            find inputs results vtk -type f -print0 | sort -z | xargs -0 sha256sum
            sha256sum resolved.json
        ) > "$work/$name-$trial.sha256"
    done
    diff -u "$work/$name-first.sha256" "$work/$name-replay.sha256"
    printf '%s: resolved inputs, JSON, CSV, and VTK match on replay\n' "$name"
}

check division examples/projects/cell-division/model.soma standard
check normal tests/fixtures/engine/tumor-spheroid/model.soma normal
check reduced tests/fixtures/engine/tumor-spheroid/model.soma reduced
