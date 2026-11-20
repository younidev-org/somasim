// Keep view and inspection controls together while the run timeline stays below the view.
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import { Icon } from "../Icon";
import type { CellDataset } from "./RunDataset";
import { readFieldNode } from "./Probe";
import type { ProbeMode, ProbeTarget } from "./Probe";

export type ViewDirection = "isometric" | "x" | "y" | "z" | "perspective";

export function ViewportTools({ direction, onDirection, mode, onMode, hasCells, hasField, onFit }: {
  direction: ViewDirection;
  onDirection: (value: ViewDirection) => void;
  mode: ProbeMode;
  onMode: (value: ProbeMode) => void;
  hasCells: boolean;
  hasField: boolean;
  onFit: () => void;
}) {
  return <div className="viewport-tools" role="group" aria-label="Viewport tools">
    <label className="inline-control">View
      <select aria-label="Camera view" value={direction} onChange={event => onDirection(event.target.value as ViewDirection)}>
        <option value="isometric">Isometric</option>
        <option value="x">Along X</option><option value="y">Along Y</option><option value="z">Along Z</option>
        <option value="perspective">Perspective</option>
      </select>
    </label>
    {(hasCells || hasField || mode !== "off") && <label className="inline-control">Probe
      <select aria-label="Probe mode" value={mode} onChange={event => onMode(event.target.value as ProbeMode)}>
        <option value="off">Off</option>
        <option value="cell" disabled={!hasCells}>Cell</option>
        <option value="field" disabled={!hasField}>Field node</option>
      </select>
    </label>}
    <button aria-label="Fit cells" title="Fit all visible layers" onClick={onFit}><Icon name="fit" />Fit view</button>
  </div>;
}

const format = (value: number) => value.toLocaleString(undefined, { maximumSignificantDigits: 7 });
const position = (point: ArrayLike<number>) => `(${Array.from(point, format).join(", ")}) µm`;

export function ProbeReadout({ target, mode, cells, field, populations }: {
  target?: ProbeTarget;
  mode: ProbeMode;
  cells: CellDataset | null;
  field: ImageData | null;
  populations: string[];
}) {
  if (mode === "off") return null;
  let details;
  if (target?.kind === "cell") {
    const slot = target.id === null ? target.slot : cells?.ids.indexOf(target.id) ?? -1;
    if (!cells || slot < 0 || slot >= cells.polyData.getNumberOfPoints()) {
      details = <p>Cell absent at this step.</p>;
    } else {
      const cellsData = cells.polyData.getPointData();
      const point = cells.polyData.getPoints().getData().subarray(slot * 3, slot * 3 + 3);
      const population = cellsData.getArrayByName("population")!.getData()[slot];
      const diameter = cellsData.getArrayByName("diameter_um")!.getData()[slot];
      const arrested = cellsData.getArrayByName("arrested")!.getData()[slot];
      details = <>
        <strong>{target.id === null ? "Cell" : `Cell #${target.id}`}</strong>
        <p>{populations[population] ?? `Population ${population}`} · {arrested ? "Arrested" : "Active"}</p>
        <p>{position(point)}</p><p>{format(diameter)} µm diameter</p>
      </>;
    }
  } else if (target?.kind === "field" && field) {
    const sample = readFieldNode(field, target.node);
    if (sample) details = <>
      <strong>{format(sample.value)} µM</strong>
      <p>Grid node {target.node.join(", ")}</p>
      <p>{position(sample.position)}</p>
    </>;
  }
  return <aside className="probe-readout" aria-label="Probe readout" aria-live="polite">
    {details ?? <p>{mode === "cell" ? "Click a cell to inspect it." : "Click the slice to sample its grid."}</p>}
  </aside>;
}
