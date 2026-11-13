#!/usr/bin/env bash
# Verify frozen inputs and deterministic outputs from the release CLI.
set -euo pipefail
export LC_ALL=C

cli="$(realpath "${1:-target/release/somasim}")"
fixtures="$(cd "$(dirname "${BASH_SOURCE[0]}")/fixtures/baseline" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

check() {
    local name="$1" model="$2" condition="$3"
    local run="$work/$name"
    "$cli" run "$fixtures/$model" "$run" --condition "$condition"
    (
        cd "$run"
        find inputs results vtk -type f -print0 | sort -z | xargs -0 sha256sum
    ) > "$work/$name.sha256"
    diff -u "$fixtures/$name.sha256" "$work/$name.sha256"
    printf '%s: inputs, JSON, CSV, and VTK match the frozen baseline\n' "$name"
}

check division cell-division standard
check normal tumor-spheroid normal
check reduced tumor-spheroid reduced
