"""Read an R1 run's PVD and agent data using ParaView's headless Python."""

import json
from pathlib import Path
import sys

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
    ids = cells.GetPointData().GetGlobalIds()
    assert [ids.GetValue(i) for i in range(count)] == list(range(1, count + 1))
    assert cells.GetPointData().HasArray("diameter_um")
    assert cells.GetPointData().HasArray("population")
    assert cells.GetPointData().HasArray("arrested")

print(f"ParaView read {len(index)} times and both endpoint agent meshes.")
