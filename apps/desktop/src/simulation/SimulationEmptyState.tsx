// Offer the same run, preview, and file commands that drive the Studio toolbar.
import { Icon } from "../Icon";
import type { ModelSummary, Status } from "../types";

export interface SimulationActions {
  canRun: boolean;
  canPreview: boolean;
  canOpen: boolean;
  onRun: () => void;
  onPreview: () => void;
  onOpen: () => void;
}

export function SimulationEmptyState({ actions, pending, status, modelName, summary, exampleDescription }: {
  actions: SimulationActions;
  pending?: "run" | "open";
  status?: Status;
  modelName: string;
  summary?: ModelSummary;
  exampleDescription?: string;
}) {
  const opening = pending === "open" || status === "succeeded";
  const issue = status === "failed" ? "Run failed" : status === "cancelled" ? "Run stopped"
    : status === "succeeded" ? "Results unavailable" : undefined;

  return <div className="viewer-start">
    <div className="model-overview">
      <div className="cell-emblem" aria-hidden="true"><i /><i /><i /><i /><i /></div>
      {pending ? <div role="status">
        <h2>{opening ? "Opening results…" : "Preparing simulation…"}</h2>
        <progress aria-label="Preparing the view" />
      </div> : <>
        <h2>{issue ?? modelName}</h2>
        {issue ? <p>{status === "cancelled" ? modelName : "Open Run files to review the log."}</p>
          : exampleDescription && <p>{exampleDescription}</p>}
        {summary && !issue && <dl className="model-metrics">
          <div><dt>Founders</dt><dd>{summary.founders.toLocaleString()}</dd></div>
          <div><dt>Steps</dt><dd>{summary.steps.toLocaleString()}</dd></div>
          <div><dt>Duration</dt><dd>{(summary.steps * summary.time_step_min).toLocaleString(undefined,
            { maximumSignificantDigits: 7 })} min</dd></div>
        </dl>}
        <div className="viewer-start-actions">
          <button type="button" className="run-command" disabled={!actions.canRun} onClick={actions.onRun}>
            <Icon name="play" />Run current model
          </button>
          <button type="button" disabled={!actions.canPreview} onClick={actions.onPreview}>
            <Icon name="preview" />Preview founders
          </button>
        </div>
        <button type="button" className="open-saved" disabled={!actions.canOpen} onClick={actions.onOpen}>
          <Icon name="folder" />Open saved run
        </button>
      </>}
    </div>
  </div>;
}
