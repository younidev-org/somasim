// Keep view and inspection controls together while the run timeline stays below the view.
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import type { Vector3 } from "@kitware/vtk.js/types";
import { useState, type ReactNode } from "react";
import { Icon } from "../Icon";
import type { CellDataset } from "./RunDataset";
import { cellPosition, readFieldGradient, readFieldNode } from "./Probe";
import type { CellTarget, ProbeMode, ProbeTarget } from "./Probe";

export type ViewDirection = "isometric" | "x" | "y" | "z" | "perspective";

export function ViewportTools({ direction, onDirection, mode, onMode, hasCells, hasField, canMeasure, onFit, children }: {
  direction: ViewDirection;
  onDirection: (value: ViewDirection) => void;
  mode: ProbeMode;
  onMode: (value: ProbeMode) => void;
  hasCells: boolean;
  hasField: boolean;
  canMeasure: boolean;
  onFit: () => void;
  children?: ReactNode;
}) {
  return <div className="viewport-tools" role="group" aria-label="Viewport tools">
    <label className="inline-control">View
      <select aria-label="Camera view" value={direction} onChange={event => onDirection(event.target.value as ViewDirection)}>
        <option value="isometric">Isometric</option>
        <option value="x">Along X</option><option value="y">Along Y</option><option value="z">Along Z</option>
        <option value="perspective">Perspective</option>
      </select>
    </label>
    <button aria-label="Fit cells" title="Fit all visible layers" onClick={onFit}><Icon name="fit" />Fit view</button>
    {children}
    {(hasCells || hasField || mode !== "off") && <label className="inline-control">Inspect
      <select aria-label="Probe mode" value={mode} onChange={event => onMode(event.target.value as ProbeMode)}>
        <option value="off">Off</option>
        <option value="cell" disabled={!hasCells}>Cell</option>
        <option value="field" disabled={!hasField}>Field node</option>
        <option value="ruler" disabled={!canMeasure}>Ruler</option>
      </select>
    </label>}
  </div>;
}

const format = (value: number) => value.toLocaleString(undefined, { maximumSignificantDigits: 7 });
const vector = (point: Vector3) => `(${point.map(format).join(", ")})`;
const position = (point: Vector3) => `${vector(point)} µm`;

export function ProbeReadout({ target, mode, cells, field, populations, visible, onCellId, ruler, onClearRuler }: {
  target?: ProbeTarget;
  mode: ProbeMode;
  cells: CellDataset | null;
  field: ImageData | null;
  populations: string[];
  visible?: number[];
  onCellId: (target: CellTarget) => void;
  ruler: Vector3[];
  onClearRuler: () => void;
}) {
  const [id, setId] = useState("");
  if (mode === "off") return null;
  let details;
  if (target?.kind === "cell") {
    const slot = target.id === null ? target.slot : cells?.ids.indexOf(target.id) ?? -1;
    const heading = <strong>{target.id === null ? "Cell" : `Cell #${target.id}`}</strong>;
    if (!cells || slot < 0 || slot >= cells.polyData.getNumberOfPoints()) {
      details = <>{heading}<p>Cell absent at this step.</p></>;
    } else if (visible && !visible.includes(slot)) {
      details = <>{heading}<p>Cell hidden by filters.</p></>;
    } else {
      const cellsData = cells.polyData.getPointData();
      const population = cellsData.getArrayByName("population")!.getData()[slot];
      const diameter = cellsData.getArrayByName("diameter_um")!.getData()[slot];
      const arrested = cellsData.getArrayByName("arrested")!.getData()[slot];
      details = <>
        {heading}
        <p>{populations[population] ?? `Population ${population}`} · {arrested ? "Arrested" : "Active"}</p>
        <p>{position(cellPosition(cells, slot))}</p><p>{format(diameter)} µm diameter</p>
      </>;
    }
  } else if (target?.kind === "field" && field) {
    const sample = readFieldNode(field, target.node);
    const gradient = readFieldGradient(field, target.node);
    if (sample) details = <>
      <strong>{format(sample.value)} µM</strong>
      <p>Grid node {target.node.join(", ")}</p>
      <p>{position(sample.position)}</p>
      {gradient && <>
        <p>∇ {vector(gradient)} µM/µm</p>
        <p>Gradient magnitude {format(Math.hypot(...gradient))} µM/µm</p>
      </>}
    </>;
  }
  if (mode === "ruler") {
    const [start, end] = ruler;
    details = <>
      {end ? <strong>{format(Math.hypot(...end.map((coordinate, axis) => coordinate - start[axis])))} µm</strong>
        : <p>{start ? "Pick the second point." : "Pick a cell center or field node."}</p>}
      {start && <p>A {position(start)}</p>}
      {end && <p>B {position(end)}</p>}
    </>;
  }
  return <aside className="probe-readout viewer-inspection" aria-label="Probe readout">
    <div aria-live="polite">
      {details ?? <p>{mode === "cell" ? "Click a cell to inspect it." : "Click the slice to sample its grid."}</p>}
    </div>
    {mode === "cell" && <form className="cell-id-lookup" onSubmit={event => {
      event.preventDefault();
      if (/^-?\d+$/.test(id.trim())) onCellId({ kind: "cell", id: BigInt(id.trim()), slot: -1 });
    }}>
      <label>Cell ID<input type="text" inputMode="numeric" pattern="-?[0-9]+" required value={id}
        onChange={event => setId(event.target.value)} /></label>
      <button type="submit">Find</button>
    </form>}
    {mode === "ruler" && ruler.length > 0 && <button type="button" onClick={onClearRuler}>Clear ruler</button>}
  </aside>;
}
