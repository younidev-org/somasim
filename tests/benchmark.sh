#!/usr/bin/env bash
# Measure the simulation process, including native VTK export, under the reference engine.
set -euo pipefail

cli="$(realpath "${1:-target/debug/somasim}")"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
printf 'Benchmark runs and logs: %s\n' "$work" >&2
printf 'Host: %s\n' "$(uname -srmo)" >&2
lscpu | sed -n '/^CPU(s):/p; /^Model name:/p' >&2
awk '/^MemTotal:/ { print }' /proc/meminfo >&2
for count in 1000 2500 4900; do
    cp -r "$repo/models/tumor-spheroid" "$work/model-$count"
    sed -i "s/count: 1000/count: $count/" "$work/model-$count/cells.yaml"
    "$cli" build "$work/model-$count" "$work/run-$count" >&2
done
printf 'initial_agents,final_agents,engine_version,threads,wall_seconds,peak_rss_kib\n'
for count in 1000 2500 4900; do
    "$cli" start "$work/run-$count" >&2
    python3 - "$work/run-$count" <<'PY'
import json
import sys
from pathlib import Path

run = Path(sys.argv[1])
meta = json.loads((run / "run.json").read_text())
snapshots = json.loads((run / "results/index.json").read_text())["snapshots"]
time = (run / "project/engine-time.csv").read_text().strip()
print(f'{snapshots[0]["total"]},{snapshots[-1]["total"]},{meta["engine_version"]},{meta["threads"]},{time}')
PY
done
