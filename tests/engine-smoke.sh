#!/usr/bin/env bash
# Verify counts, response, field evolution, seeded repeatability, and OS-level stop.
set -euo pipefail

cli="$(realpath "${1:-target/debug/somasim}")"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
example="$repo/models/tumor-spheroid"
work="$(mktemp -d)"
printf 'Smoke test runs and logs: %s\n' "$work"

"$cli" validate "$example"
for condition in normal reduced; do
    "$cli" run "$example" "$work/$condition" --condition "$condition"
done
"$cli" run "$example" "$work/repeat" --condition normal

cp -r "$example" "$work/diffusion-model"
# One inert immune cell leaves only diffusion and the fixed supply to evolve the field.
cat > "$work/diffusion-model/cells.yaml" <<'YAML'
schema_version: 1
types:
  - id: marker
    diameter_um: 7
populations:
  - id: marker
    cell_type: marker
    count: 1
    center_um: [0, 0, 0]
    radius_um: 0
YAML
sed -i -e 's/decay_per_min: .*/decay_per_min: 0/' "$work/diffusion-model/environment.yaml"
sed -i -e 's/steps: 30/steps: 24/' -e 's/initial_oxygen_um: 40/initial_oxygen_um: 0/' "$work/diffusion-model/experiment.yaml"
"$cli" run "$work/diffusion-model" "$work/diffusion" --condition normal

# Cancel after the engine has exported step zero, while the simulation is active.
sed -i -e 's/steps: 24/steps: 1000000/' -e 's/snapshot_interval: 5/snapshot_interval: 100000/' "$work/diffusion-model/experiment.yaml"
"$cli" run "$work/diffusion-model" "$work/cancel" &
pid=$!
started=false
for _ in {1..1200}; do
    if grep -q 'SomaSim step 0/' "$work/cancel/run.log" 2>/dev/null; then
        "$cli" stop "$work/cancel"
        started=true
        break
    fi
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep .1
done
if ! "$started"; then
    kill -INT "$pid" 2>/dev/null || true
    wait "$pid" || true
    echo 'The cancellable simulation did not export step zero' >&2
    exit 1
fi
if wait "$pid"; then
    echo 'Expected a cancelled process' >&2
    exit 1
fi

python3 - "$work" <<'PY'
import json
import sys
from pathlib import Path

root = Path(sys.argv[1])


def load(run, path):
    return json.loads((root / run / path).read_text())


normal = load("normal", "results/index.json")["snapshots"]
reduced = load("reduced", "results/index.json")["snapshots"]
repeat = load("repeat", "results/index.json")["snapshots"]
diffusion = load("diffusion", "results/index.json")["snapshots"]
assert normal[0]["counts"] == reduced[0]["counts"] == [1000, 100]
assert load("normal", "results/0.json")["cells"] == load("reduced", "results/0.json")["cells"]
assert normal[-1]["counts"][0] > normal[0]["counts"][0], normal
reduced_tumor = reduced[-1]["counts"][0]
assert reduced_tumor > 0, reduced
assert reduced[-1]["arrested"][0] / reduced_tumor > normal[-1]["arrested"][0] / normal[-1]["counts"][0], reduced
assert reduced[-1]["counts"][0] < normal[-1]["counts"][0], reduced
assert normal == repeat
for step in (0, 30):
    assert load("normal", f"results/{step}.json") == load("repeat", f"results/{step}.json")
assert diffusion[0]["field_range_um"] == [0, 40]
assert 0 < diffusion[-1]["field_range_um"][0] < 40, diffusion
assert diffusion[-1]["field_range_um"][1] == 40
assert diffusion[-1]["step"] == 24
assert load("cancel", "run.json")["status"] == "cancelled"
print("Engine smoke checks passed.")
PY
