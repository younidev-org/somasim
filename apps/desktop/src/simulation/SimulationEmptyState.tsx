// Offer the same run, preview, and file commands that drive the Studio toolbar.
import { Icon } from "../Icon";
import type { Status } from "../types";

export interface SimulationActions {
  canRun: boolean;
  canPreview: boolean;
  canOpen: boolean;
  onRun: () => void;
  onPreview: () => void;
  onOpen: () => void;
}

export function SimulationEmptyState({ actions, pending, status, exampleDescription }: {
  actions: SimulationActions;
  pending?: "run" | "open";
  status?: Status;
  exampleDescription?: string;
}) {
  if (pending) return <div className="viewer-start" role="status">
    <progress aria-label="Preparing the view" />
    <h2>{pending === "open" || status === "succeeded" ? "Opening results…" : "Preparing simulation…"}</h2>
    <p>Saved frames will appear here when the run is ready.</p>
  </div>;

  const heading = status === "failed" ? "Run failed" : status === "cancelled" ? "Run stopped"
    : status === "succeeded" ? "Results unavailable" : "Simulation workspace";
  return <div className="viewer-start">
    <span className="viewer-start-icon"><Icon name="simulation" /></span>
    <h2>{heading}</h2>
    {status === "failed" || status === "succeeded" ? <p>Check the error above or open Run files for the log.</p>
      : exampleDescription && <p>{exampleDescription}</p>}
    <div className="viewer-start-actions">
      <button type="button" className="run-command" disabled={!actions.canRun} onClick={actions.onRun}>
        <Icon name="play" />Run current model
      </button>
      <button type="button" disabled={!actions.canPreview} onClick={actions.onPreview}>
        <Icon name="preview" />Preview founders
      </button>
      <button type="button" disabled={!actions.canOpen} onClick={actions.onOpen}>
        <Icon name="folder" />Open saved run
      </button>
    </div>
  </div>;
}
