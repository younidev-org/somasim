// Render run commands and reports independently of the simulation viewport.
import { useEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { RunComparison } from "../analysis/RunComparison";
import { PathField } from "../studio/PathField";
import { studioApi } from "../studioApi";
import { ToolbarPopover } from "../studio/ToolbarPopover";
import type { ActionFeedback } from "../studio/useActionFeedback";
import type { SimulationState } from "./useSimulation";

export type RunStart = "validating" | "preparing";

export function RunButtons({ phase, active, canRun, canStop, modalOpen, onRun, onStop }: {
  phase?: RunStart;
  active: boolean;
  canRun: boolean;
  canStop: boolean;
  modalOpen: boolean;
  onRun: () => void;
  onStop: () => void;
}) {
  const runButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (modalOpen || event.key !== "Enter" || !(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey
        || event.isComposing || event.repeat) return;
      // Capture Ctrl+Enter before Monaco can change the text.
      event.preventDefault();
      event.stopPropagation();
      runButton.current?.click();
    }
    window.addEventListener("keydown", shortcut, true);
    return () => window.removeEventListener("keydown", shortcut, true);
  }, [modalOpen]);

  const label = phase === "validating" ? "Validating…" : phase === "preparing" ? "Preparing…" : active ? "Running…" : "Run model";
  return <div className="run-actions" role="group" aria-label="Simulation commands">
    <button className="stop-command" aria-label="Stop run" title="Stop run" disabled={!canStop} onClick={onStop}>
      <Icon name="stop" /><span>Stop</span>
    </button>
    <button ref={runButton} className="run-command" aria-label="Run model" aria-keyshortcuts="Control+Enter Meta+Enter"
      title="Validate and run the model (Ctrl+Enter)" disabled={!canRun} onClick={onRun}>
      <Icon name="play" />{label}<kbd>Ctrl+Enter</kbd>
    </button>
  </div>;
}

export function RunProgress({ phase, run }: { phase?: RunStart; run: Pick<SimulationState, "active" | "status" | "inspection"> }) {
  if (!run.active && !phase) return null;
  const step = run.inspection?.log.match(/SomaSim step (\d+)\/(\d+)/g)?.at(-1)?.match(/(\d+)\/(\d+)/);
  const label = phase === "validating" ? "Validating model…"
    : phase === "preparing" || !run.status ? "Preparing run…"
      : step ? `Step ${step[1]} / ${step[2]}` : "Running…";
  return <div className="run-progress">
    <span>{label}</span>
    <progress aria-label="Simulation steps" value={run.active && step ? Number(step[1]) : undefined}
      max={run.active && step ? Number(step[2]) : undefined} />
  </div>;
}

export function RunFiles({ run, hidden, feedback }: {
  run: Pick<SimulationState, "path" | "active" | "status" | "inspection" | "openRun" | "openExports">;
  hidden: boolean;
  feedback: Pick<ActionFeedback, "busy" | "perform" | "setNotice">;
}) {
  const [path, setPath] = useState("");
  const { busy, perform, setNotice } = feedback;
  async function exportCopy() {
    const destination = await studioApi.choosePath("export_directory");
    if (destination === null) return;
    const output = await studioApi.copyExports(run.path, destination);
    setNotice(`VTK exports copied to ${output}`);
  }

  return <ToolbarPopover id="run-files" className="run-details" label="Run files" icon="files" hidden={hidden}>
    <PathField id="run-path" label="Saved run directory" value={path} onChange={setPath}
      onPick={path => void perform(() => run.openRun(path))} intent="open_run" current={run.path}
      placeholder="Run directory path" disabled={busy || run.active} />
    <div className="button-row">
      <button disabled={busy || run.active || !path.trim()} onClick={() => void perform(() => run.openRun(path.trim()))}>
        <Icon name="folder" />Open run
      </button>
      {run.status === "succeeded" && <>
        <button disabled={busy} onClick={() => void perform(run.openExports)}>
          <Icon name="folder" />Open VTK exports
        </button>
        <button disabled={busy} onClick={() => void perform(exportCopy)}>
          <Icon name="export" />Copy VTK exports…
        </button>
      </>}
    </div>
    {run.path && <p className="path">{run.path}</p>}
    <RunComparison currentPath={run.path} />
    {run.inspection?.timing_report && <details><summary>Timing report</summary><pre>{run.inspection.timing_report}</pre></details>}
    {run.inspection && <details><summary>Run log</summary><pre>{run.inspection.log || "Waiting for simulation output…"}</pre></details>}
  </ToolbarPopover>;
}
