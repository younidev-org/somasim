// Keep the WebGL context and camera alive while stepping through a saved run.
import { forwardRef, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import type { Vector3 } from "@kitware/vtk.js/types";
import type { Region } from "../types";
import type { CellDataset } from "./RunDataset";
import { measurePoint, probeCell, probeField } from "./Probe";
import type { ProbeMode, ProbeTarget } from "./Probe";
import { CellFilters, defaultCellFilters, filterCells } from "./CellFilters";
import type { FieldPalette } from "./FieldControls";
import { ProbeReadout, ViewportTools } from "./ViewportTools";
import type { ViewDirection } from "./ViewportTools";
import { createVtkScene } from "./VtkScene";
import type { SkyboxPreset } from "./useSkybox";
import "./viewer.css";

export interface VtkViewerHandle {
  capture(transparent?: boolean): Promise<Blob>;
  visiblePopulations(): number[];
}

interface VtkViewerProps {
  cells: CellDataset | null;
  regions: Region[];
  allRegions?: Region[];
  field: ImageData | null;
  fieldName: string;
  axis: number;
  index: number;
  range?: [number, number];
  palette?: FieldPalette;
  opacity: number;
  loading: boolean;
  loadFailed: boolean;
  step?: number;
  requestedStep?: number;
  populations: string[];
  skybox: SkyboxPreset;
}

export default forwardRef<VtkViewerHandle, VtkViewerProps>(function VtkViewer({ cells, regions, allRegions = regions,
  field, fieldName, axis, index, range, palette = "soma", opacity, loading, loadFailed, step, requestedStep, populations, skybox }, ref) {
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<ReturnType<typeof createVtkScene>>();
  const press = useRef<[number, number]>();
  const [error, setError] = useState("");
  const [direction, setDirection] = useState<ViewDirection>("isometric");
  const [mode, setMode] = useState<ProbeMode>("off");
  const [target, setTarget] = useState<ProbeTarget>();
  const [ruler, setRuler] = useState<Vector3[]>([]);
  const [filters, setFilters] = useState(defaultCellFilters);
  const visible = useMemo(() => filterCells(cells, filters, allRegions), [cells, filters, allRegions]);
  const count = cells?.polyData.getNumberOfPoints() ?? 0;
  const visibleCount = visible?.length ?? count;
  const displayedField = range ? field : null;
  const hasGeometry = visibleCount > 0 || !!displayedField || regions.length > 0;

  useImperativeHandle(ref, () => ({
    async capture(transparent = false) {
      if (!scene.current) throw new Error("The viewport is unavailable.");
      return scene.current.capture(transparent);
    },
    visiblePopulations() {
      if (!cells) return [];
      const slots = cells.polyData.getPointData().getArrayByName("population")!.getData();
      const present = new Set<number>();
      if (visible) for (const slot of visible) present.add(slots[slot]);
      else for (const population of slots) present.add(population);
      return Array.from(present).sort((a, b) => a - b);
    },
  }), [cells, visible]);

  useEffect(() => {
    if (!host.current) return;
    try {
      const active = createVtkScene(host.current);
      scene.current = active;
      return () => { scene.current = undefined; active.delete(); };
    } catch {
      setError("WebGL is unavailable. Counts and exports are still available.");
    }
  }, []);
  useEffect(() => { scene.current?.replaceRegions(regions); }, [regions]);
  useEffect(() => { scene.current?.setCells(cells, visible); }, [cells, visible]);
  useEffect(() => { scene.current?.setSlice(displayedField, axis, index, range, palette); }, [displayedField, axis, index, range, palette]);
  useEffect(() => { scene.current?.setSliceOpacity(opacity); }, [opacity]);
  useEffect(() => { scene.current?.setSkybox(skybox); }, [skybox]);
  useEffect(() => { scene.current?.setRuler(ruler); }, [ruler]);
  // Apply all layer and appearance updates before drawing this committed viewer state once.
  useEffect(() => {
    scene.current?.draw();
    if (host.current && step !== undefined) host.current.dataset.renderedStep = String(step);
  }, [cells, visible, regions, displayedField, axis, index, range, palette, opacity, skybox, ruler, step]);
  useEffect(() => { setTarget(previous => previous?.kind === "field" ? undefined : previous); }, [fieldName, axis, index]);
  useEffect(() => { setTarget(previous => previous?.kind === "cell" && previous.id === null ? undefined : previous); }, [cells]);

  function inspect(x: number, y: number) {
    const ray = scene.current?.ray(x, y);
    if (!ray) return;
    if (mode === "cell" && cells) setTarget(probeCell(cells, ray, visible));
    if (mode === "field" && displayedField) setTarget(probeField(displayedField, axis, index, ray));
    if (mode === "ruler") {
      const point = measurePoint(cells, visible, displayedField, axis, index, ray);
      if (point) setRuler(previous => previous.length === 1 ? [previous[0], point] : [point]);
    }
  }

  return <div className="viewport" data-skybox={skybox}>
    <div className="canvas-host" ref={host} role="img" aria-label="3D view of cell positions, field slices and regions"
      data-probing={mode !== "off"}
      onPointerDown={event => { if (event.button === 0) press.current = [event.clientX, event.clientY]; }}
      onPointerCancel={() => { press.current = undefined; }}
      onPointerUp={event => {
        const start = press.current;
        press.current = undefined;
        if (mode !== "off" && start && Math.hypot(event.clientX - start[0], event.clientY - start[1]) < 4) {
          inspect(event.clientX, event.clientY);
        }
      }} />
    {(error || (!hasGeometry && !cells && !loadFailed)) && <p className="viewport-message">
      {error || (loading ? "Loading snapshot…" : "Run a model or open a saved run.")}
    </p>}
    {loading && cells && !error && <span className="snapshot-loading" role="status">Loading step {requestedStep}…</span>}
    {cells && count === 0 && !error && <p className={hasGeometry ? "empty-frame" : "viewport-message"}>No cells at this step.</p>}
    {count > 0 && visibleCount === 0 && !error && <p className="empty-frame">No cells match the filters.</p>}
    {(hasGeometry || cells) && !error && <ViewportTools direction={direction} mode={mode} hasCells={!!cells} hasField={!!displayedField}
      canMeasure={visibleCount > 0 || !!displayedField}
      onDirection={value => { setDirection(value); scene.current?.orient(value); }}
      onMode={value => { setMode(value); setTarget(undefined); setRuler([]); }}
      onFit={() => scene.current?.fit()}>
      {cells && <CellFilters filters={filters} onChange={setFilters} populations={populations} regions={allRegions}
        count={count} visible={visibleCount} />}
    </ViewportTools>}
    {!error && <ProbeReadout target={target} mode={mode} cells={cells} field={displayedField} populations={populations}
      visible={visible} onCellId={setTarget} ruler={ruler} onClearRuler={() => setRuler([])} />}
  </div>;
});
