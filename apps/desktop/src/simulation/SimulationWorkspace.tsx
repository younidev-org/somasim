// Keep the viewer mounted while switching tabs so the camera and selected frame survive.
import { lazy, Suspense, useMemo, useRef, useState, type CSSProperties } from "react";
import { Counts } from "../analysis/Counts";
import { MeasurementPanel } from "../analysis/MeasurementPanel";
import { FieldControls, fieldDisplayRange, fieldExtent, fieldPalettes } from "../viewer/FieldControls";
import type { FieldPalette, FieldRangeMode } from "../viewer/FieldControls";
import { cellsFromFrame } from "../viewer/RunDataset";
import { populationColor } from "../viewer/populationColor";
import type { SkyboxPreset } from "../viewer/useSkybox";
import type { VtkViewerHandle } from "../viewer/VtkViewer";
import type { PlacementPreview, Region, Theme } from "../types";
import { PlaybackControls } from "./PlaybackControls";
import { composeScreenshot } from "./screenshot";
import { ScreenshotDialog } from "./ScreenshotDialog";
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

export function SimulationWorkspace({ run, visible, theme, skybox, onDialogChange, onScreenshotSaved }: {
  run: Pick<SimulationState, "path" | "placement" | "active" | "results" | "playback" | "inspection">;
  visible: boolean;
  theme: Theme;
  skybox: SkyboxPreset;
  onDialogChange: (open: boolean) => void;
  onScreenshotSaved: () => void;
}) {
  const { path, placement, active, results, playback } = run;
  const { available, field, frame, slice, sample, ready, loading, selectField } = playback.dataset;
  const viewer = useRef<VtkViewerHandle>(null);
  const analysis = useRef<HTMLElement>(null);
  const [analysisWidth, setAnalysisWidth] = useState(310);
  const [measurementsHidden, setMeasurementsHidden] = useState(false);
  const [axis, setAxis] = useState(2);
  const [sliceIndex, setSliceIndex] = useState<number>();
  const [showRegions, setShowRegions] = useState(true);
  const [opacity, setOpacity] = useState(0.74);
  const [palette, setPalette] = useState<FieldPalette>("soma");
  const [rangeMode, setRangeMode] = useState<FieldRangeMode>("run");
  const [manualRange, setManualRange] = useState<[string, string]>(["", ""]);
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
  const displayRange = useMemo(() => fieldDisplayRange(slice, axis, plane, range, rangeMode, manualRange),
    [slice, axis, plane, range, rangeMode, manualRange]);
  const hasMeasurements = !placement && !!sample && !!results?.measurements?.length;
  const showMeasurements = hasMeasurements && !measurementsHidden;
  const dock = <aside className={`result-dock${hasMeasurements && measurementsHidden ? " measurements-collapsed" : ""}`}
    id="result-dock" ref={analysis} aria-label="Simulation results">
    {placement ? <PlacementSummary placement={placement} /> : sample && results
      ? <>
        {hasMeasurements && <div id="measurement-results" hidden={measurementsHidden}>
          <MeasurementPanel key={path} data={results} selected={sample} theme={theme}
            onStep={step => {
              const index = results.snapshots.findIndex(entry => entry.step === step);
              if (index >= 0) playback.seek(index);
            }} />
        </div>}
        <Counts data={results} selected={sample} theme={theme} />
      </>
      : <section>
          <h2 className="pane-heading">Cell counts</h2>
          <p className="no-samples">No sampled results.</p>
        </section>}
    {!placement && regions.length > 0 && <section className="region-summary">
      <h2 className="pane-heading">Named regions</h2>
      <ul>{regions.map(region => <li key={region.name}>{region.name} · {region.shape}</li>)}</ul>
    </section>}
  </aside>;
  function resizeAnalysis(width: number) {
    setAnalysisWidth(Math.round(Math.min(620, window.innerWidth * 0.5, Math.max(245, width))));
  }

  async function capture(includeAnalysis: boolean, transparent: boolean) {
    const source = viewer.current;
    if (!source || (!placement && (!sample || !ready))) throw new Error("Wait for the current snapshot to finish loading.");
    const populationNames = placement?.populations ?? results?.populations ?? [];
    const condition = run.inspection?.record.condition;
    const caption = placement ? "Founder placement · Step 0 · 0 min"
      : `Step ${sample?.step} · ${sample?.time_min} min${condition ? ` · ${condition}` : ""}`;
    const coordinate = slice ? slice.getOrigin()[axis] + plane * slice.getSpacing()[axis] : undefined;
    const legend = {
      caption,
      populations: source.visiblePopulations().map(index => ({ index, name: populationNames[index] ?? `Population ${index}` })),
      field: !placement && field && displayRange && coordinate !== undefined ? {
        name: field, location: `${"XYZ"[axis]} = ${coordinate} µm`, range: displayRange, colors: fieldPalettes[palette].rgb,
      } : undefined,
      regions: showRegions ? regions.map(region => `${region.name} (${region.shape})`) : [],
    };
    return composeScreenshot(await source.capture(transparent), legend, transparent, includeAnalysis ? analysis.current : undefined);
  }

  return <div className={`simulation-workspace${showMeasurements ? " with-measurements" : ""}`}
    style={showMeasurements ? { "--analysis-width": `${analysisWidth}px` } as CSSProperties : undefined}
    id="simulation-workspace" role="tabpanel"
    aria-labelledby="simulation-tab" hidden={!visible}>
    {hasMeasurements && dock}
    {showMeasurements && <div className="analysis-resize" role="separator" aria-label="Resize measurements" aria-orientation="vertical"
        aria-controls="result-dock" aria-valuemin={245} aria-valuemax={620} aria-valuenow={analysisWidth} tabIndex={0}
        onPointerDown={event => {
          if (event.button === 0) event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={event => {
          if (event.currentTarget.hasPointerCapture(event.pointerId) && analysis.current) {
            resizeAnalysis(event.clientX - analysis.current.getBoundingClientRect().left);
          }
        }}
        onKeyDown={event => {
          const current = analysis.current?.getBoundingClientRect().width ?? analysisWidth;
          const width = event.key === "ArrowLeft" ? current - 20 : event.key === "ArrowRight" ? current + 20
            : event.key === "Home" ? 245 : event.key === "End" ? 620 : undefined;
          if (width !== undefined) {
            event.preventDefault();
            resizeAnalysis(width);
          }
        }} />}
    <section className="workspace" aria-labelledby="viewer-heading">
      <div className="pane-heading">
        <h2 id="viewer-heading">{placement ? "Placement preview" : "Cell viewer"}</h2>
        <div className="viewer-heading-actions">
          <span className="view-units" title="Position and diameter in micrometers">XYZ · µm</span>
          {hasMeasurements && <button type="button" aria-expanded={showMeasurements} aria-controls="measurement-results"
            onClick={() => setMeasurementsHidden(value => !value)}>{showMeasurements ? "Hide measurements" : "Show measurements"}</button>}
          <ScreenshotDialog enabled={!active && (!!placementCells || ready)} hasAnalysis={!placement && !!sample}
            pause={playback.pause} capture={capture} onDialogChange={onDialogChange} onSaved={onScreenshotSaved} />
        </div>
      </div>
      <div className="workspace-body">
        <Suspense fallback={<div className="viewport"><p className="viewport-message">Loading viewer…</p></div>}>
          <VtkViewer key={`${path}:${placement ? "preview" : "run"}`} ref={viewer} cells={placementCells ?? frame}
            regions={showRegions ? regions : noRegions} allRegions={regions}
            field={placement ? null : slice} fieldName={placement ? "" : field}
            axis={axis} index={plane} range={displayRange} palette={palette} opacity={opacity} skybox={skybox}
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
        }} index={plane} onIndex={setSliceIndex} range={displayRange} regions={regions.length}
          opacity={opacity} onOpacity={setOpacity} showRegions={showRegions} onShowRegions={setShowRegions}
          palette={palette} onPalette={setPalette} rangeMode={rangeMode} onRangeMode={setRangeMode}
          manualRange={manualRange} onManualRange={setManualRange} />
        {!placement && <PlaybackControls playback={playback} />}
      </div>
    </section>
    {!hasMeasurements && dock}
  </div>;
}
