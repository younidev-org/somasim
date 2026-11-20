// Keep the WebGL context and camera alive while stepping through a saved run.
import { useEffect, useRef, useState } from "react";
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import type { Region } from "../types";
import type { CellDataset } from "./RunDataset";
import { probeCell, probeField } from "./Probe";
import type { ProbeMode, ProbeTarget } from "./Probe";
import { ProbeReadout, ViewportTools } from "./ViewportTools";
import type { ViewDirection } from "./ViewportTools";
import { createVtkScene } from "./VtkScene";
import type { SkyboxPreset } from "./useSkybox";

export default function VtkViewer({ cells, regions, field, fieldName, axis, index, range, opacity, loading, step,
  requestedStep, populations, skybox }: {
  cells: CellDataset | null;
  regions: Region[];
  field: ImageData | null;
  fieldName: string;
  axis: number;
  index: number;
  range?: [number, number];
  opacity: number;
  loading: boolean;
  step?: number;
  requestedStep?: number;
  populations: string[];
  skybox: SkyboxPreset;
}) {
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<ReturnType<typeof createVtkScene>>();
  const press = useRef<[number, number]>();
  const [error, setError] = useState("");
  const [direction, setDirection] = useState<ViewDirection>("isometric");
  const [mode, setMode] = useState<ProbeMode>("off");
  const [target, setTarget] = useState<ProbeTarget>();
  const count = cells?.polyData.getNumberOfPoints() ?? 0;
  const hasGeometry = count > 0 || !!field || regions.length > 0;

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
  useEffect(() => { scene.current?.setCells(cells); }, [cells]);
  useEffect(() => { scene.current?.setSlice(field, axis, index, range); }, [field, axis, index, range]);
  useEffect(() => { scene.current?.setSliceOpacity(opacity); }, [opacity]);
  useEffect(() => { scene.current?.setSkybox(skybox); }, [skybox]);
  useEffect(() => {
    scene.current?.draw();
    if (host.current && step !== undefined) host.current.dataset.renderedStep = String(step);
  }, [cells, regions, field, axis, index, range, step]);
  useEffect(() => { setTarget(previous => previous?.kind === "field" ? undefined : previous); }, [fieldName, axis, index]);
  useEffect(() => { setTarget(previous => previous?.kind === "cell" && previous.id === null ? undefined : previous); }, [cells]);

  function inspect(x: number, y: number) {
    const ray = scene.current?.ray(x, y);
    if (!ray) return;
    if (mode === "cell" && cells) setTarget(probeCell(cells, ray));
    if (mode === "field" && field) setTarget(probeField(field, axis, index, ray));
  }

  return <div className="viewport" data-skybox={skybox}>
    <div className="canvas-host" ref={host} role="img" aria-label="3D view of cell positions, field slices and regions"
      data-probing={mode !== "off"}
      onPointerDown={event => { if (event.button === 0) press.current = [event.clientX, event.clientY]; }}
      onPointerUp={event => {
        const start = press.current;
        press.current = undefined;
        if (mode !== "off" && start && Math.hypot(event.clientX - start[0], event.clientY - start[1]) < 4) {
          inspect(event.clientX, event.clientY);
        }
      }} />
    {(error || (!hasGeometry && !cells)) && <p className="viewport-message">
      {error || (loading ? "Loading snapshot…" : "Run a model or open a saved run.")}
    </p>}
    {loading && cells && !error && <span className="snapshot-loading" role="status">Loading step {requestedStep}…</span>}
    {cells && count === 0 && !error && <p className={hasGeometry ? "empty-frame" : "viewport-message"}>No cells at this step.</p>}
    {hasGeometry && !error && <ViewportTools direction={direction} mode={mode} hasCells={count > 0} hasField={!!field}
      onDirection={value => { setDirection(value); scene.current?.orient(value); }}
      onMode={value => { setMode(value); setTarget(undefined); }}
      onFit={() => scene.current?.fit()} />}
    {!error && <ProbeReadout target={target} mode={mode} cells={cells} field={field} populations={populations} />}
  </div>;
}
