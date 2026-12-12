// Decode the serial exports used by ParaView. Keep exact IDs separate from vtk.js's 32-bit ID arrays.
import vtkDataArray from "@kitware/vtk.js/Common/Core/DataArray";
import vtkPolyData, { type vtkPolyData as PolyData } from "@kitware/vtk.js/Common/DataModel/PolyData";
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import vtkXMLImageDataReader from "@kitware/vtk.js/IO/XML/XMLImageDataReader";
import vtkXMLPolyDataReader from "@kitware/vtk.js/IO/XML/XMLPolyDataReader";
import type { Frame, Snapshot } from "../types";

export interface CellDataset {
  polyData: PolyData;
  ids: readonly (bigint | null)[];
}

function exactIds(bytes: ArrayBuffer, count: number) {
  // SomaSim writes inline, uncompressed little-endian Int64 with an eight-byte length prefix.
  const xml = new TextDecoder().decode(bytes);
  const encoded = /<DataArray\b(?=[^>]*\bName="cell_id")[^>]*>([^<]*)<\/DataArray>/.exec(xml)?.[1];
  if (!encoded) throw new Error("VTK cell IDs are missing.");
  const raw = Uint8Array.from(atob(encoded.trim()), byte => byte.charCodeAt(0));
  if (raw.byteLength !== 8 * (count + 1)) throw new Error("Invalid VTK cell ID array size.");
  const view = new DataView(raw.buffer);
  if (view.getBigUint64(0, true) !== BigInt(count) * 8n) throw new Error("Invalid VTK cell ID header.");
  return Array.from({ length: count }, (_, index) => view.getBigInt64(8 * (index + 1), true));
}

export function readCells(bytes: ArrayBuffer, sample: Snapshot): CellDataset {
  const reader = vtkXMLPolyDataReader.newInstance();
  try {
    if (!reader.parseAsArrayBuffer(bytes)) throw new Error("Cannot read cell PolyData.");
    const polyData = reader.getOutputData<PolyData>();
    const count = polyData?.getNumberOfPoints() ?? 0;
    const time = polyData?.getFieldData().getArrayByName("TimeValue")?.getData()[0];
    if (!polyData || count !== sample.total || time !== sample.time_min) {
      throw new Error(`Cell export does not match the saved index at step ${sample.step}.`);
    }
    for (const name of ["diameter_um", "population", "arrested"]) {
      if (polyData.getPointData().getArrayByName(name)?.getNumberOfTuples() !== count) {
        throw new Error(`Invalid ${name} array at step ${sample.step}.`);
      }
    }
    return { polyData, ids: count ? exactIds(bytes, count) : [] };
  } finally {
    reader.delete();
  }
}

export function readField(bytes: ArrayBuffer, name: string, sample: Snapshot): ImageData {
  const reader = vtkXMLImageDataReader.newInstance();
  try {
    if (!reader.parseAsArrayBuffer(bytes)) throw new Error(`Cannot read ImageData for ${name}.`);
    const image = reader.getOutputData<ImageData>();
    // Some historical grids omit TimeValue. If supplied, it must belong to this frame.
    const time = image?.getFieldData().getArrayByName("TimeValue")?.getData()[0];
    if (time !== undefined && time !== sample.time_min) {
      throw new Error(`Field ${name} does not match the saved index at step ${sample.step}.`);
    }
    const scalars = image?.getPointData().getArrayByName(`${name}_um`);
    if (!scalars || scalars.getNumberOfTuples() !== image.getNumberOfPoints()) {
      throw new Error(`Invalid concentration array for ${name}.`);
    }
    image.getPointData().setScalars(scalars);
    return image;
  } finally {
    reader.delete();
  }
}

/** Placement previews and older archives share the same glyph mapper as saved VTK cells. */
export function cellsFromFrame(frame: Frame): CellDataset {
  const polyData = vtkPolyData.newInstance();
  const positions = new Float64Array(frame.cells.length * 3);
  const diameters = new Float64Array(frame.cells.length);
  const populations = new Uint32Array(frame.cells.length);
  const arrested = new Uint8Array(frame.cells.length);
  const ids = frame.cells.map((cell, index) => {
    positions.set(cell.position_um, index * 3);
    diameters[index] = cell.diameter_um;
    populations[index] = cell.population;
    arrested[index] = Number(cell.arrested);
    return cell.id !== undefined && Number.isSafeInteger(cell.id) ? BigInt(cell.id) : null;
  });
  polyData.getPoints().setData(positions, 3);
  polyData.getPointData().addArray(vtkDataArray.newInstance({ name: "diameter_um", values: diameters }));
  polyData.getPointData().addArray(vtkDataArray.newInstance({ name: "population", values: populations }));
  polyData.getPointData().addArray(vtkDataArray.newInstance({ name: "arrested", values: arrested }));
  return { polyData, ids };
}
