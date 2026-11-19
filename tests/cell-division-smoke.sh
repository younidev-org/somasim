#!/usr/bin/env bash
# Verify that a single founder grows, divides, and remains visible through the final frame.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
cli="$(realpath "${1:-target/debug/somasim}")"
work="$(mktemp -d)"
"$cli" run examples/projects/cell-division/model.soma "$work/run" --condition standard
python3 - "$work/run" <<'PY'
import json
import sys
from pathlib import Path

results = Path(sys.argv[1]) / "results"
snapshots = json.loads((results / "index.json").read_text())["snapshots"]
assert snapshots[0]["total"] == 1
assert snapshots[-1]["time_min"] == 120
assert len(snapshots) == 61
assert all(right["total"] >= left["total"] for left, right in zip(snapshots, snapshots[1:]))
division = next(frame for frame in snapshots if frame["total"] == 2)
before = next(frame for frame in snapshots if frame["step"] == division["step"] - 2)
cells_before = json.loads((results / f'{before["step"]}.json').read_text())["cells"]
daughters = json.loads((results / f'{division["step"]}.json').read_text())["cells"]
assert all(cell["diameter_um"] < cells_before[0]["diameter_um"] for cell in daughters)
assert 8 <= snapshots[-1]["total"] <= 256
print(f'Cell division passed: {snapshots[0]["total"]} to {snapshots[-1]["total"]} cells.')
PY
