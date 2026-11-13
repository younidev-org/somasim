#!/usr/bin/env python3
"""Measure the coupled acceptance fixture at a fixed four-minute duration."""

import argparse
import base64
import csv
import json
import math
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET


def main():
    """Run timestep and resolution sweeps and verify the exported sealed amount."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="path to the built SomaSim CLI")
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    fixture = Path(__file__).resolve().parent / "fixtures/engine/coupled-acceptance"
    writer = csv.writer(sys.stdout)
    writer.writerow([
        "nodes_per_axis", "dt_min", "first_active_min", "final_separation_um",
        "final_receiver_diameter_um", "final_peak_um", "final_amount_fmol",
    ])

    # Keep physical duration and rates fixed. Separate time and space sweeps.
    with tempfile.TemporaryDirectory(prefix="somasim-sensitivity-") as directory:
        root = Path(directory)
        for resolution, dt in [(9, 1.0), (9, 0.5), (9, 0.25), (9, 0.125), (17, 0.125), (33, 0.125)]:
            case = root / f"n{resolution}-dt{dt}"
            model = case / "model"
            model.mkdir(parents=True)
            steps = round(4.0 / dt)
            for source in fixture.glob("*.yaml"):
                content = source.read_text()
                content = re.sub(r"resolution: \d+", f"resolution: {resolution}", content)
                content = re.sub(r"^time_step_min: .*$", f"time_step_min: {dt}", content, flags=re.M)
                content = re.sub(r"^steps: \d+$", f"steps: {steps}", content, flags=re.M)
                (model / source.name).write_text(content)

            run = case / "run"
            subprocess.run([cli, "run", model, run], check=True, stdout=subprocess.DEVNULL)
            frames = [
                json.loads((run / f"results/{step}.json").read_text())
                for step in range(1, steps + 1)
            ]
            active = next((frame["time_min"] for frame in frames if not frame["cells"][1]["arrested"]), None)
            final = frames[-1]
            a, b = final["cells"]
            xml = ET.parse(run / f"vtk/field-cue-{steps}.vti")
            payload = base64.b64decode(xml.findtext(".//DataArray"))
            (byte_count,) = struct.unpack_from("<Q", payload)
            if byte_count != len(payload) - 8 or byte_count != resolution**3 * 8:
                raise ValueError("Unexpected field payload size")
            concentrations = struct.unpack_from(f"<{resolution**3}d", payload, 8)
            if any(not math.isfinite(value) or value < 0 for value in concentrations):
                raise ValueError("Expected finite nonnegative concentrations")
            spacing = 16.0 / (resolution - 1)
            amount = math.fsum(concentrations) * 1e-6 * spacing**3
            # One sender secretes 8e-5 fmol/min for four minutes with no sinks.
            if not math.isclose(amount, 0.00032, rel_tol=0.0, abs_tol=1e-12):
                raise ValueError(f"Unexpected sealed field amount {amount}")
            writer.writerow([
                resolution, dt, active, f"{math.dist(a['position_um'], b['position_um']):.9f}",
                f"{b['diameter_um']:.9f}", f"{max(concentrations):.9f}", f"{amount:.9f}",
            ])


if __name__ == "__main__":
    main()
