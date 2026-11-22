// Read saved run indexes independently of the viewer so comparison never resets playback.
import { useMemo, useState } from "react";
import { PathField } from "../studio/PathField";
import { studioApi } from "../studioApi";
import type { Results } from "../types";
import { alignedSamples, sharedMetrics } from "./compareRuns";

type SavedRun = { condition: string; results: Results };

async function loadRun(path: string, label: "A" | "B"): Promise<SavedRun> {
  try {
    const { record } = await studioApi.inspect(path);
    if (record.status !== "succeeded") throw new Error(`Run is ${record.status}. Select a successful run.`);
    return { condition: record.condition, results: await studioApi.results(path) };
  } catch (failure) {
    const message = failure instanceof Error ? failure.message : String(failure);
    throw new Error(`Run ${label}: ${message}`);
  }
}

const number = (value: number | null) => value === null ? "—" : value.toLocaleString(undefined, {
  maximumSignificantDigits: 12,
});

export function RunComparison({ currentPath }: { currentPath: string }) {
  const [left, setLeft] = useState("");
  const [right, setRight] = useState("");
  const [pair, setPair] = useState<[SavedRun, SavedRun]>();
  const [metric, setMetric] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const metrics = useMemo(() => pair ? sharedMetrics(pair[0].results, pair[1].results) : [], [pair]);
  const selected = metrics[metric];
  const rows = useMemo(() => pair && selected ? alignedSamples(pair[0].results, pair[1].results, selected) : [],
    [pair, selected]);
  const last = rows.at(-1);

  function edit(setPath: (path: string) => void, path: string) {
    // A result always describes the pair currently shown in the inputs.
    setPath(path);
    setPair(undefined);
    setError("");
  }

  async function compare() {
    if (busy || !left.trim() || !right.trim()) return;
    setBusy(true);
    setError("");
    setPair(undefined);
    try {
      setPair(await Promise.all([loadRun(left.trim(), "A"), loadRun(right.trim(), "B")]));
      setMetric(0);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  }

  return <details className="run-comparison">
    <summary>Compare saved runs</summary>
    <form onSubmit={event => { event.preventDefault(); void compare(); }} aria-busy={busy}>
      {([
        ["A", left, setLeft],
        ["B", right, setRight],
      ] as const).map(([label, path, setPath]) => <div className="comparison-input" key={label}>
        <PathField label={`Run ${label} directory`} value={path} onChange={path => edit(setPath, path)}
          intent="open_run" current={currentPath} placeholder="Saved run directory" disabled={busy} />
        <button type="button" disabled={!currentPath || busy} aria-label={`Use open run as ${label}`}
          onClick={() => edit(setPath, currentPath)}>Use open run</button>
      </div>)}
      <div className="button-row">
        <button type="button" disabled={busy || left === right} onClick={() => {
          setLeft(right);
          setRight(left);
          setPair(pair && [pair[1], pair[0]]);
          setMetric(0);
          setError("");
        }}>Swap A and B</button>
        <button type="submit" disabled={busy || !left.trim() || !right.trim()}>{busy ? "Loading…" : "Compare runs"}</button>
      </div>
    </form>
    {error && <p className="error" role="alert">{error}</p>}
    {pair && <div className="comparison-results">
      <p>A: <strong>{pair[0].condition}</strong> · B: <strong>{pair[1].condition}</strong></p>
      <p>Exact shared snapshot times in minutes. No interpolation.</p>
      <label>Metric<select value={metric} onChange={event => setMetric(Number(event.target.value))}>
        {metrics.map((entry, index) => <option value={index} key={index}>{entry.label} ({entry.unit})</option>)}
      </select></label>
      {last ? <>
        <p className="comparison-summary" role="status">{rows.length} shared times · Latest at {number(last.time)} min · B − A {number(last.difference)}{last.difference !== null && ` ${selected.unit}`}</p>
        <div className="comparison-table" tabIndex={0} role="region" aria-label="Aligned results">
          <table>
            <thead><tr><th scope="col">Time (min)</th><th scope="col">A ({selected.unit})</th><th scope="col">B ({selected.unit})</th><th scope="col">B − A ({selected.unit})</th></tr></thead>
            <tbody>{rows.map(row => <tr key={row.time}><th scope="row">{number(row.time)}</th>
              <td>{number(row.a)}</td><td>{number(row.b)}</td><td>{number(row.difference)}</td></tr>)}</tbody>
          </table>
        </div>
      </> : <p role="status">No shared snapshot times.</p>}
    </div>}
  </details>;
}
