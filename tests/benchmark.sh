#!/usr/bin/env bash
# Time simulation and export for both conditions of the full tumor/immune example.
set -euo pipefail

cli="$(realpath "${1:-target/release/somasim}")"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
printf 'Benchmark runs and logs: %s\n' "$work" >&2
printf 'condition,initial_agents,final_agents,arrested,engine_version,threads,wall_seconds,peak_rss_kib\n'
for condition in normal reduced; do
    /usr/bin/time -f '%e,%M' -o "$work/$condition.csv" \
        "$cli" run "$repo/tests/fixtures/engine/tumor-spheroid/model.soma" "$work/$condition" --condition "$condition" >&2
    python3 - "$work/$condition" <<'PY'
import json
import sys
from pathlib import Path

run = Path(sys.argv[1])
meta = json.loads((run / "run.json").read_text())
frames = json.loads((run / "results/index.json").read_text())["snapshots"]
timing = run.with_suffix(".csv").read_text().strip()
print(f'{run.name},{frames[0]["total"]},{frames[-1]["total"]},{sum(frames[-1]["arrested"])},{meta["engine_version"]},{meta["threads"]},{timing}')
PY
done
