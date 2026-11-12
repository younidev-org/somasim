"""Decode BioDynaMo's parallel VTK files using the pinned ParaView VTK readers."""

import json
import pathlib
import sys

from vtkmodules.vtkIOXML import (
    vtkXMLPImageDataReader,
    vtkXMLPUnstructuredGridReader,
)


def read(path, reader_type):
    reader = reader_type()
    if not reader.CanReadFile(str(path)):
        raise ValueError(f"cannot read {path}")
    reader.SetFileName(str(path))
    errors = []
    reader.AddObserver("ErrorEvent", lambda *_: errors.append(str(path)))
    reader.Update()
    if errors or reader.GetErrorCode():
        raise ValueError(f"VTK error reading {path}")
    return reader.GetOutput()


def decode(agent_path, field_path):
    grid = read(agent_path, vtkXMLPUnstructuredGridReader)
    points = grid.GetPointData()
    diameter = points.GetArray("diameter_")
    population = points.GetArray("population_")
    arrested = points.GetArray("arrested_")
    if grid.GetNumberOfPoints() and not all((diameter, population, arrested)):
        raise ValueError(f"missing cell arrays in {agent_path}")
    cells = [
        [
            grid.GetPoint(i),
            diameter.GetValue(i),
            population.GetValue(i),
            bool(arrested.GetValue(i)),
        ]
        for i in range(grid.GetNumberOfPoints())
    ]
    field = read(field_path, vtkXMLPImageDataReader)
    concentrations = field.GetPointData().GetArray("Substance Concentration")
    if concentrations is None:
        raise ValueError(f"missing field array in {field_path}")
    low, high = concentrations.GetRange()
    return {"cells": cells, "field_range_um": [low, high]}


def main():
    native, output, field, steps, interval = sys.argv[1:]
    native = pathlib.Path(native)
    steps, interval = int(steps), int(interval)
    indices = list(range(0, steps, interval)) + [steps]
    with open(output, "x", encoding="utf-8") as target:
        for step in indices:
            frame = decode(
                native / f"SomaCell-{step}.pvtu", native / f"{field}-{step}.pvti"
            )
            frame["step"] = step
            print(json.dumps(frame, allow_nan=False, separators=(",", ":")), file=target)


if __name__ == "__main__":
    main()
