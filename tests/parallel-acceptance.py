#!/usr/bin/env python3
"""Measure a release run and require exact scientific files across worker counts."""

import argparse
import hashlib
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent.parent
LUNG = ROOT / "tests/fixtures/engine/tumor-lung/model.soma"


def scientific_hashes(run):
    """Compare complete exported data independently of timing and worker metadata."""
    hashes = {}
    for directory in ("results", "vtk"):
        for path in sorted((run / directory).iterdir()):
            if path.is_file():
                with path.open("rb") as stream:
                    hashes[str(path.relative_to(run))] = hashlib.file_digest(stream, "sha256").hexdigest()
    return hashes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")

    # Keep fates and field exchange active, but make the stencil the dominant phase.
    model = (LUNG.read_text()
             .replace("Resolution = 17", "Resolution = 129")
             .replace("Diffusion = 1 um2/min", "Diffusion = 0.1 um2/min")
             .replace("Growth = 50 um3/min\n    DivideAt = 10 um", "Growth = 1 um3/min")
             .replace("Steps = 12", "Steps = 160")
             .replace("SnapshotInterval = 2", "SnapshotInterval = 160"))
    samples = {workers: [] for workers in (1, 2, 4)}
    reference = None
    with tempfile.TemporaryDirectory(prefix="somasim-parallel-") as work:
        work = Path(work)
        source = work / "model.soma"
        source.write_text(model)
        for repeat in range(args.repeats):
            # Alternate order so all counts share warm and cold runs.
            order = (1, 2, 4) if repeat % 2 == 0 else (4, 2, 1)
            for workers in order:
                output = work / f"run-{repeat}-{workers}"
                peak = output.with_suffix(".rss")
                subprocess.run([
                    "/usr/bin/time", "-f", "%M", "-o", peak, str(args.cli.resolve(strict=True)),
                    "run", source, output, "--condition", "supplied", "--threads", str(workers),
                ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                timing = json.loads((output / "timing.json").read_text())
                final = json.loads((output / "results/index.json").read_text())["snapshots"][-1]
                assert final["step"] == 160 and final["total"] == 24
                hashes = scientific_hashes(output)
                if reference is None:
                    reference = hashes
                assert hashes == reference, (workers, repeat)
                samples[workers].append((
                    timing["effective_threads"], timing["wall_seconds"]["total"],
                    timing["field_transport_seconds"], int(peak.read_text()),
                ))
    for requested, records in samples.items():
        effective, wall, transport, memory = zip(*records)
        print(f"requested={requested} effective={min(effective)} "
              f"median_total_s={median(wall):.4f} median_field_s={median(transport):.4f} "
              f"peak_rss_kib={max(memory)}")


if __name__ == "__main__":
    main()
