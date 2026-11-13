"""Read Rust agent and optional concentration field time series using ParaView's headless Python."""

import json
from math import isclose
from pathlib import Path
import sys
from xml.etree import ElementTree

from paraview import servermanager, simple

run = Path(sys.argv[1])
index = json.loads((run / "results/index.json").read_text())["snapshots"]
reader = simple.PVDReader(FileName=str(run / "vtk/cells.pvd"))
assert list(reader.TimestepValues) == [frame["time_min"] for frame in index]

for frame in (index[0], index[-1]):
    reader.UpdatePipeline(frame["time_min"])
    cells = servermanager.Fetch(reader)
    if cells.IsA("vtkMultiBlockDataSet"):
        assert cells.GetNumberOfBlocks() == 1
        cells = cells.GetBlock(0)
    count = frame["total"]
    assert cells.GetNumberOfPoints() == count
    assert cells.GetNumberOfVerts() == count
    point_data = cells.GetPointData()
    snapshot = json.loads((run / f"results/{frame['step']}.json").read_text())
    assert len(snapshot["cells"]) == count
    if count:
        ids = point_data.GetGlobalIds()
        assert ids and ids.GetName() == "cell_id"
        diameters = point_data.GetArray("diameter_um")
        populations = point_data.GetArray("population")
        arrested = point_data.GetArray("arrested")
        for i, cell in enumerate(snapshot["cells"]):
            vertex = cells.GetCell(i)
            assert vertex.GetNumberOfPoints() == 1 and vertex.GetPointId(0) == i
            assert ids.GetValue(i) == cell["id"]
            assert all(
                isclose(a, b, abs_tol=1e-12)
                for a, b in zip(cells.GetPoint(i), cell["position_um"])
            )
            assert isclose(diameters.GetValue(i), cell["diameter_um"])
            assert populations.GetValue(i) == cell["population"]
            assert arrested.GetValue(i) == cell["arrested"]

    # A standalone VTP file also advertises its time without the collection.
    mesh = ElementTree.parse(run / f"vtk/cells-{frame['step']}.vtp")
    time = mesh.findtext("./PolyData/FieldData/DataArray[@Name='TimeValue']")
    assert time is not None and float(time) == frame["time_min"]

print(f"ParaView read {len(index)} times and both endpoint agent meshes.")

series = [
    (run / f"vtk/field-{name}.pvd", f"{name}_um", name)
    for name in index[0].get("field_ranges_um", {})
]
if (run / "vtk/oxygen.pvd").is_file():
    series.append((run / "vtk/oxygen.pvd", "oxygen_um", None))
for path, scalar, field in series:
    reader = simple.PVDReader(FileName=str(path))
    assert list(reader.TimestepValues) == [frame["time_min"] for frame in index]
    for frame in (index[0], index[-1]):
        reader.UpdatePipeline(frame["time_min"])
        grid = servermanager.Fetch(reader)
        if grid.IsA("vtkMultiBlockDataSet"):
            assert grid.GetNumberOfBlocks() == 1
            grid = grid.GetBlock(0)
        assert grid.IsA("vtkImageData")
        x, y, z = grid.GetDimensions()
        assert x == y == z >= 3
        data = grid.GetPointData().GetScalars()
        assert data and data.GetName() == scalar
        assert data.GetNumberOfTuples() == x * y * z
        expected = frame["field_range_um"] if field is None else frame["field_ranges_um"][field]
        assert all(isclose(a, b, abs_tol=1e-12) for a, b in zip(data.GetRange(), expected))
    print(f"ParaView read {len(index)} times and both endpoint grids for {scalar}.")
