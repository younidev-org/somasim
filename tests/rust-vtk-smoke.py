"""Read Rust agent and optional oxygen time series using ParaView's headless Python."""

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

oxygen_series = run / "vtk/oxygen.pvd"
if oxygen_series.is_file():
    oxygen = simple.PVDReader(FileName=str(oxygen_series))
    assert list(oxygen.TimestepValues) == [frame["time_min"] for frame in index]
    for frame in (index[0], index[-1]):
        oxygen.UpdatePipeline(frame["time_min"])
        grid = servermanager.Fetch(oxygen)
        if grid.IsA("vtkMultiBlockDataSet"):
            assert grid.GetNumberOfBlocks() == 1
            grid = grid.GetBlock(0)
        assert grid.IsA("vtkImageData")
        x, y, z = grid.GetDimensions()
        assert x == y == z >= 3
        data = grid.GetPointData().GetScalars()
        assert data and data.GetName() == "oxygen_um"
        assert data.GetNumberOfTuples() == x * y * z
        assert all(
            isclose(a, b, abs_tol=1e-12)
            for a, b in zip(data.GetRange(), frame["field_range_um"])
        )
    print(f"ParaView read {len(index)} times and both endpoint oxygen grids.")
