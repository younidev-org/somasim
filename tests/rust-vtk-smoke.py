"""Use ParaView to compare saved VTK frames with the run's viewer and counts data."""

import csv
from hashlib import sha256
from itertools import permutations
import json
from math import isclose
from pathlib import Path
import sys
from xml.etree import ElementTree

from paraview import servermanager, simple
from vtkmodules.util.numpy_support import vtk_to_numpy


def read_json(path):
    """Read data emitted by a completed run."""
    return json.loads(path.read_text())


def fetch(reader, time):
    """Unwrap the single serial dataset behind a collection entry."""
    reader.UpdatePipeline(time)
    data = servermanager.Fetch(reader)
    if data.IsA("vtkMultiBlockDataSet"):
        assert data.GetNumberOfBlocks() == 1
        data = data.GetBlock(0)
    assert data is not None
    return data


def check_time(path, dataset, time):
    """Check time is retained even when a file is opened without its collection."""
    xml = ElementTree.parse(path)
    saved = xml.findtext(f"./{dataset}/FieldData/DataArray[@Name='TimeValue']")
    assert saved is not None and float(saved) == time, path.name


def check_cells(root, timeline, counts, populations):
    """Compare every sampled vertex, point array, and counts row against the viewer."""
    reader = simple.PVDReader(FileName=str(root / "vtk/cells.pvd"))
    assert list(reader.TimestepValues) == [frame["time_min"] for frame in timeline]
    assert len(counts) == len(timeline)
    for entry, row in zip(timeline, counts):
        snapshot = read_json(root / f"results/{entry['step']}.json")
        assert snapshot["step"] == entry["step"] == int(row["step"])
        assert snapshot["time_min"] == entry["time_min"] == float(row["time_min"])
        cells = fetch(reader, entry["time_min"])
        assert cells.IsA("vtkPolyData")
        count = entry["total"]
        assert cells.GetNumberOfPoints() == cells.GetNumberOfVerts() == count
        assert len(snapshot["cells"]) == int(row["total"]) == count
        point_data = cells.GetPointData()
        if count:
            ids = point_data.GetGlobalIds()
            assert ids and ids.GetName() == "cell_id"
            diameters = point_data.GetArray("diameter_um")
            types = point_data.GetArray("population")
            arrested = point_data.GetArray("arrested")
        population_counts = [0] * len(populations)
        arrest_counts = [0] * len(populations)
        for index, cell in enumerate(snapshot["cells"]):
            vertex = cells.GetCell(index)
            assert vertex.GetNumberOfPoints() == 1 and vertex.GetPointId(0) == index
            assert ids.GetValue(index) == cell["id"]
            assert all(
                isclose(a, b, abs_tol=1e-12)
                for a, b in zip(cells.GetPoint(index), cell["position_um"])
            )
            assert isclose(diameters.GetValue(index), cell["diameter_um"], abs_tol=1e-12)
            population = cell["population"]
            assert types.GetValue(index) == population
            assert arrested.GetValue(index) == cell["arrested"]
            population_counts[population] += 1
            arrest_counts[population] += int(cell["arrested"])
        assert population_counts == entry["counts"]
        assert arrest_counts == entry["arrested"]
        for slot, name in enumerate(populations):
            assert int(row[f"count_{name}"]) == population_counts[slot]
            assert int(row[f"arrested_{name}"]) == arrest_counts[slot]
        check_time(root / f"vtk/cells-{entry['step']}.vtp", "PolyData", entry["time_min"])
    print(f"ParaView matched {len(timeline)} cell frames and counts rows.")


def contains(region, point):
    """Match closed region geometry using the resolved metadata's coordinates."""
    if region["shape"] == "box":
        return all(low <= value <= high for low, value, high in zip(
            region["min_um"], point, region["max_um"]
        ))
    assert region["shape"] == "sphere"
    return sum((a - b) ** 2 for a, b in zip(point, region["center_um"])) <= region["radius_um"] ** 2


def check_initial_nodes(grid, field, regions):
    """Check asymmetric initial nodes, including permutations that catch axis transposition."""
    size = field["resolution"]
    boundary = field["boundary"]
    probes = set(permutations((1, min(2, size - 1), min(3, size - 1))))
    probes.update([(0, 0, 0), (size // 2,) * 3])
    for node in probes:
        x, y, z = node
        # VTK stores point data in x-fastest order. Check that ordering against physical positions.
        slot = x + size * (y + size * z)
        point = grid.GetPoint(slot)
        origin = grid.GetOrigin()
        spacing = grid.GetSpacing()
        assert point == tuple(start + index * step for start, index, step in zip(origin, node, spacing))
        expected = field["initial_um"]
        if boundary["policy"] == "fixed_concentration" and any(i in (0, size - 1) for i in node):
            expected = boundary["concentration_um"]
        else:
            for supply in field["regional_supply"]:
                initial = supply["initial_um"]
                if initial is not None and contains(regions[supply["region_index"]], point):
                    expected = initial
        assert grid.GetScalarComponentAsDouble(*node, 0) == expected, (field["name"], node)


def check_field(root, timeline, counts, resolved, field, timed_files, digests):
    """Compare field timestamps, lattice geometry, ranges, and an independent initial sample."""
    name = field["name"]
    reader = simple.PVDReader(FileName=str(root / f"vtk/field-{name}.pvd"))
    assert list(reader.TimestepValues) == [frame["time_min"] for frame in timeline]
    for entry, row in zip(timeline, counts):
        grid = fetch(reader, entry["time_min"])
        assert grid.IsA("vtkImageData")
        size = field["resolution"]
        assert grid.GetDimensions() == (size,) * 3
        assert grid.GetOrigin() == (resolved["bounds_um"][0],) * 3
        assert grid.GetSpacing() == (field["spacing_um"],) * 3
        data = grid.GetPointData().GetScalars()
        assert data and data.GetName() == f"{name}_um"
        assert data.GetNumberOfTuples() == size ** 3
        if digests is not None:
            nodes = vtk_to_numpy(data).astype("<f8", copy=False)
            digests[entry["step"]] = sha256(nodes.tobytes()).hexdigest()
        snapshot = read_json(root / f"results/{entry['step']}.json")
        expected = entry["field_ranges_um"][name]
        assert snapshot["field_ranges_um"][name] == expected
        assert [float(row[f"min_{name}_um"]), float(row[f"max_{name}_um"])] == expected
        assert all(isclose(a, b, abs_tol=1e-12) for a, b in zip(data.GetRange(), expected))
        if timed_files:
            check_time(root / f"vtk/field-{name}-{entry['step']}.vti", "ImageData", entry["time_min"])
        if entry["step"] == 0:
            check_initial_nodes(grid, field, resolved["regions"])
    print(f"ParaView matched {len(timeline)} ImageData frames for {name}.")


def main(root, digest_path=None):
    """Verify the complete time series and shared physical units for a saved Soma run."""
    index = read_json(root / "results/index.json")
    timeline = index["snapshots"]
    with (root / "results/counts.csv").open(newline="") as file:
        counts = list(csv.DictReader(file))
    resolved = read_json(root / "resolved.json")
    assert resolved["units"]["length"] == "µm"
    assert resolved["units"]["time"] == "min"
    assert resolved["units"]["concentration"] == "µM"
    tagged = "schema_version" in index
    if tagged:
        regions = read_json(root / "vtk/regions.json")
        assert regions["schema_version"] == index["schema_version"] == resolved["output_schema_version"]
        assert regions["length_unit"] == resolved["units"]["length"]
        assert regions["regions"] == resolved["regions"]
    check_cells(root, timeline, counts, index["populations"])
    digests = {}
    for field in resolved["fields"]:
        if field["active"]:
            nodes = digests.setdefault(field["name"], {}) if digest_path else None
            check_field(root, timeline, counts, resolved, field, tagged, nodes)
    if digest_path:
        digest_path.write_text(json.dumps(digests))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]) if len(sys.argv) > 2 else None)
