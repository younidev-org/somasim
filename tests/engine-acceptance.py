#!/usr/bin/env python3
"""Check four biological engine fixtures and measure a release CLI on Linux."""

import argparse
import csv
import json
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile


REPO = Path(__file__).resolve().parent.parent
FIXTURES = REPO / "tests/fixtures/engine"


def measure(cli, fixture, condition, time_step, scale, repeats, root):
    """Run one case with a fixed physical duration and snapshot cadence."""
    model = root / "model"
    model.mkdir()
    experiment = (fixture / "experiment.yaml").read_text()
    original_step, steps, cadence = (
        float(re.search(rf"^{key}: (\S+)", experiment, re.M)[1])
        for key in ("time_step_min", "steps", "snapshot_interval")
    )
    for key, value in (
        ("time_step_min", time_step),
        ("steps", round(original_step * steps / time_step)),
        ("snapshot_interval", round(original_step * cadence / time_step)),
    ):
        experiment = re.sub(rf"^{key}: .*", f"{key}: {value}", experiment, flags=re.M)
    (model / "experiment.yaml").write_text(experiment)
    (model / "environment.yaml").write_bytes((fixture / "environment.yaml").read_bytes())
    cells = (fixture / "cells.yaml").read_text()
    (model / "cells.yaml").write_text(
        re.sub(r"\bcount: (\d+)", lambda match: f"count: {int(match[1]) * scale}", cells)
    )

    wall_seconds, mechanics_seconds, rss_kib = [], [], []
    reference = None
    for repeat in range(repeats):
        run = root / f"run-{repeat}"
        memory = run.with_suffix(".rss")
        subprocess.run(
            ["/usr/bin/time", "-f", "%M", "-o", memory, cli,
             "run", model, run, "--condition", condition],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        index = json.loads((run / "results/index.json").read_bytes())
        report = json.loads((run / "timing.json").read_bytes())
        initial, final = index["snapshots"][0], index["snapshots"][-1]
        assert final["time_min"] == original_step * steps
        outcome = initial["counts"], final["counts"], final["arrested"]
        if reference is None:
            reference = outcome
        assert outcome == reference, (fixture.name, condition, outcome, reference)
        wall_seconds.append(report["wall_seconds"]["total"])
        mechanics_seconds.append(report["phase_seconds"]["mechanics"])
        rss_kib.append(int(memory.read_text()))
    return (*reference, median(wall_seconds), median(mechanics_seconds), max(rss_kib))


def main():
    """Check supplied and unsupplied endpoints and emit measurements as CSV."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="release SomaSim executable")
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    cli = args.cli.resolve(strict=True)
    writer = csv.writer(sys.stdout)
    writer.writerow([
        "fixture", "condition", "dt_min", "founder_scale", "initial_counts",
        "final_counts", "final_arrested", "median_runtime_s", "median_mechanics_s",
        "max_peak_rss_kib",
    ])
    cases = [
        (REPO / "models/cell-division", "standard"),
        (FIXTURES / "mixed-interactions", "standard"),
        (FIXTURES / "lung-tumor", "supplied"),
        (FIXTURES / "kidney-bacteria", "supplied"),
    ]
    for fixture, condition in cases:
        configurations = [(1.0, 1), (0.5, 1), (0.25, 1), (1.0, 4), (1.0, 16)]
        conditions = [(condition, dt, scale) for dt, scale in configurations]
        if condition == "supplied":
            conditions.append(("unsupplied", 1.0, 1))
        for supply, dt, scale in conditions:
            with tempfile.TemporaryDirectory(prefix="somasim-acceptance-") as directory:
                result = measure(cli, fixture, supply, dt, scale, args.repeats, Path(directory))
            initial, final, arrested, wall, mechanics, rss = result
            if fixture.name == "mixed-interactions":
                assert final == [4 * scale, 0, 4 * scale], final
            elif supply == "unsupplied":
                assert final == initial == arrested, (initial, final, arrested)
            else:
                assert sum(final) > sum(initial), (final, arrested)
                if scale == 1:
                    assert sum(arrested) == 0, arrested
            writer.writerow([fixture.name, supply, dt, scale, initial, final, arrested,
                             f"{wall:.6f}", f"{mechanics:.6f}", rss])


if __name__ == "__main__":
    main()
