// Keep the viewer mounted while switching tabs so the camera and selected frame survive.
import { lazy, Suspense, useMemo, useState } from "react";
import { Counts } from "../analysis/Counts";
import { FieldControls, fieldExtent } from "../viewer/FieldControls";
import { cellsFromFrame } from "../viewer/RunDataset";
import { populationColor } from "../viewer/populationColor";
import type { SkyboxPreset } from "../viewer/useSkybox";
import type { PlacementPreview, Region, Theme } from "../types";
import { PlaybackControls } from "./PlaybackControls";
import type { SimulationState } from "./useSimulation";

const VtkViewer = lazy(() => import("../viewer/VtkViewer"));
const noRegions: Region[] = [];

function PlacementSummary({ placement }: { placement: PlacementPreview }) {
  const counts = useMemo(() => {
    const totals = placement.populations.map(() => 0);
    for (const cell of placement.cells) totals[cell.population]++;
    return totals;
  }, [placement]);

  return <section className="placement-summary">
    <h2 className="pane-heading">Founder placement</h2>
    <div className="counts-body">
      <p>{placement.cells.length.toLocaleString()} seeded cells</p>
      <ul aria-label="Seeded populations">
        {placement.populations.map((name, index) => (
          <li key={name}><span className="swatch" style={{ background: populationColor(index) }} />{name} · {counts[index].toLocaleString()}</li>
        ))}
      </ul>
      {placement.regions.length > 0 && <ul aria-label="Named regions">
        {placement.regions.map(region => <li key={region.name}>{region.name} · {region.shape}</li>)}
      </ul>}
    </div>
  </section>;
}

export function SimulationWorkspace({ run, visible, theme, skybox }: {
  run: Pick<SimulationState, "path" | "placement" | "active" | "results" | "playback">;
  visible: boolean;
  theme: Theme;
  skybox: SkyboxPreset;
}) {
  const { path, placement, active, results, playback } = run;
  const { available, field, frame, slice, sample, loading, selectField } = playback.dataset;
  const [axis, setAxis] = useState(2);
  const [sliceIndex, setSliceIndex] = useState<number>();
  const [showRegions, setShowRegions] = useState(true);
  const [opacity, setOpacity] = useState(0.74);
  const placementCells = useMemo(() => placement
    ? cellsFromFrame({ step: 0, time_min: 0, cells: placement.cells }) : null, [placement]);
  const regions = placement?.regions ?? available.regions;
  const [first, last] = fieldExtent(slice, axis);
  const plane = Math.min(last, Math.max(first, sliceIndex ?? Math.floor((first + last) / 2)));
  const range = useMemo(() => {
    if (!field || !results) return undefined;
    let combined: [number, number] | undefined;
    for (const sample of results.snapshots) {
      const values = sample.field_ranges_um?.[field] ?? (field === "oxygen" ? sample.field_range_um : undefined);
      if (!values) continue;
      combined = combined ? [Math.min(combined[0], values[0]), Math.max(combined[1], values[1])] : values;
    }
    return combined;
  }, [field, results]);
  return <div className="simulation-workspace" id="simulation-workspace" role="tabpanel"
    aria-labelledby="simulation-tab" hidden={!visible}>
    <section className="workspace" aria-labelledby="viewer-heading">
      <div className="pane-heading">
        <h2 id="viewer-heading">{placement ? "Placement preview" : "Cell viewer"}</h2>
        <span className="view-units" title="Position and diameter in micrometers">XYZ · µm</span>
      </div>
      <div className="workspace-body">
        <Suspense fallback={<div className="viewport"><p className="viewport-message">Loading viewer…</p></div>}>
          <VtkViewer key={`${path}:${placement ? "preview" : "run"}`} cells={placementCells ?? frame}
            regions={showRegions ? regions : noRegions} field={placement ? null : slice} fieldName={placement ? "" : field}
            axis={axis} index={plane} range={range} opacity={opacity} skybox={skybox}
            loading={!placement && (active || loading)} step={placement ? undefined : sample?.step}
            requestedStep={playback.selected?.step} populations={placement?.populations ?? results?.populations ?? []} />
        </Suspense>
      </div>
      <div className="viewer-controls">
        <FieldControls fields={placement ? [] : available.fields} field={placement ? "" : field} onField={name => {
          selectField(name);
          setSliceIndex(undefined);
        }} image={slice} axis={axis} onAxis={value => {
          setAxis(value);
          setSliceIndex(undefined);
        }} index={plane} onIndex={setSliceIndex} range={range} regions={regions.length}
          opacity={opacity} onOpacity={setOpacity} showRegions={showRegions} onShowRegions={setShowRegions} />
        {!placement && <PlaybackControls playback={playback} />}
      </div>
    </section>
    <aside className="result-dock" aria-label="Simulation results">
      {placement ? <PlacementSummary placement={placement} /> : sample && results
        ? <Counts data={results} selected={sample} theme={theme} />
        : <section>
            <h2 className="pane-heading">Cell counts</h2>
            <p className="no-samples">No sampled results.</p>
          </section>}
      {!placement && regions.length > 0 && <section className="region-summary">
        <h2 className="pane-heading">Named regions</h2>
        <ul>{regions.map(region => <li key={region.name}>{region.name} · {region.shape}</li>)}</ul>
      </section>}
    </aside>
  </div>;
}
