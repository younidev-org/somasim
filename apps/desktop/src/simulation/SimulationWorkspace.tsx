// Keep the viewer mounted while switching tabs so the camera and selected frame survive.
import { useMemo } from "react";
import { Counts } from "../analysis/Counts";
import { CellViewer } from "../viewer/CellViewer";
import { populationColor } from "../viewer/populationColor";
import type { PlacementPreview, Theme } from "../types";
import { PlaybackControls } from "./PlaybackControls";
import type { SimulationState } from "./useSimulation";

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

export function SimulationWorkspace({ run, visible, theme }: {
  run: Pick<SimulationState, "path" | "placement" | "active" | "results" | "playback">;
  visible: boolean;
  theme: Theme;
}) {
  const { path, placement, active, results, playback } = run;
  const placementFrame = useMemo(() => placement ? { step: 0, time_min: 0, cells: placement.cells } : null, [placement]);
  return <div className="simulation-workspace" id="simulation-workspace" role="tabpanel"
    aria-labelledby="simulation-tab" hidden={!visible}>
    <section className="workspace" aria-labelledby="viewer-heading">
      <div className="pane-heading">
        <h2 id="viewer-heading">{placement ? "Placement preview" : "Cell viewer"}</h2>
        <span className="view-units" title="Position and diameter in micrometers">XYZ · µm</span>
      </div>
      <div className="workspace-body">
        <CellViewer key={`${path}:${placement ? "preview" : "run"}`} frame={placementFrame ?? playback.frame}
          regions={placement?.regions} active={active} />
      </div>
      {!placement && <PlaybackControls playback={playback} />}
    </section>
    <aside className="result-dock" aria-label="Simulation results">
      {placement ? <PlacementSummary placement={placement} /> : playback.selected && results
        ? <Counts data={results} selected={playback.selected} theme={theme} />
        : <section>
            <h2 className="pane-heading">Cell counts</h2>
            <p className="no-samples">No sampled results.</p>
          </section>}
    </aside>
  </div>;
}
