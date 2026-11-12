// Studio's YAML editing, run supervision, and saved-result workflow.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { CellViewer } from "./CellViewer";
import { Counts } from "./Counts";
import type { Frame, Inspection, Results, Sources, Status } from "./types";
import "./style.css";

const files = ["environment", "cells", "experiment"] as const;
const finished = (status: Status) => ["succeeded", "failed", "cancelled"].includes(status);

function App() {
  const [sources, setSources] = useState<Sources>({ environment: "", cells: "", experiment: "" });
  const [file, setFile] = useState<(typeof files)[number]>("environment");
  const [modelPath, setModelPath] = useState("");
  const [openPath, setOpenPath] = useState("");
  const [runPath, setRunPath] = useState("");
  const [conditions, setConditions] = useState<string[]>([]);
  const [condition, setCondition] = useState("");
  const [validated, setValidated] = useState(false);
  const [inspection, setInspection] = useState<Inspection>();
  const [results, setResults] = useState<Results>();
  const [frame, setFrame] = useState<Frame | null>(null);
  const [index, setIndex] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [active, setActive] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  function load(sources: Sources) {
    setSources(sources);
    setValidated(false);
    setNotice("");
  }

  async function action(task: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await task();
    } catch (error) {
      setError(String(error));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void action(async () => load(await invoke<Sources>("example")));
  }, []);

  useEffect(() => {
    if (!runPath) return;
    let current = true;
    let timer: ReturnType<typeof setTimeout>;
    const inspect = async () => {
      try {
        const data = await invoke<Inspection>("inspect", { path: runPath });
        if (!current) return;
        setInspection(data);
        if (data.record.status === "succeeded") {
          const converted = await invoke<Results>("results", { path: runPath });
          if (current) setResults(converted);
        }
        if (data.record.error) setError(data.record.error);
        if (!current) return;
        if (finished(data.record.status)) setActive(false);
        else if (active) timer = setTimeout(inspect, 500);
      } catch (error) {
        if (!current) return;
        setError(String(error));
        if (active) timer = setTimeout(inspect, 1000);
      }
    };
    void inspect();
    return () => { current = false; clearTimeout(timer); };
  }, [runPath, active]);

  const selected = results?.snapshots[index];
  const step = selected?.step;
  useEffect(() => {
    if (step === undefined) return;
    let current = true;
    invoke<Frame>("snapshot", { path: runPath, step })
      .then(data => { if (current) setFrame(data); })
      .catch(error => { if (current) setError(String(error)); });
    return () => { current = false; };
  }, [runPath, step]);

  useEffect(() => {
    if (!playing || !results) return;
    const timer = setInterval(() => setIndex(previous => (previous + 1) % results.snapshots.length), 500);
    return () => clearInterval(timer);
  }, [playing, results]);

  function showRun(path: string) {
    if (path === runPath) return;
    setInspection(undefined);
    setResults(undefined);
    setFrame(null);
    setIndex(0);
    setPlaying(false);
    setRunPath(path);
  }

  const status = inspection?.record.status;
  const progress = inspection?.log.match(/SomaSim step (\d+)\/(\d+)/g)?.at(-1)?.match(/(\d+)\/(\d+)/);
  return (
    <>
      <header className="app-header">
        <h1>SomaSim Studio</h1>
        {status && <span role="status" className={`status ${status}`}>{status}</span>}
      </header>
      <main>
        <section className="editor" aria-labelledby="model-heading">
          <div className="section-heading"><h2 id="model-heading">Model</h2>
            <button disabled={busy} onClick={() => void action(async () => load(await invoke<Sources>("example")))}>Load example</button>
          </div>
          <label htmlFor="model-path">Model directory</label>
          <input id="model-path" value={modelPath} onChange={event => setModelPath(event.target.value)} placeholder="/path/to/model" />
          <div className="button-row">
            <button disabled={busy || !modelPath.trim()} onClick={() => void action(async () => load(await invoke<Sources>("open_model", { path: modelPath })))}>Open</button>
            <button disabled={busy || !modelPath.trim()} onClick={() => void action(async () => {
              await invoke("save_copy", { path: modelPath, sources });
              setNotice("Model copy saved.");
            })}>Save as new copy</button>
          </div>
          <div className="files" aria-label="Model files">
            {files.map(name => <button key={name} aria-pressed={name === file} onClick={() => setFile(name)}>{name}.yaml</button>)}
          </div>
          <textarea aria-label={`${file}.yaml`} spellCheck={false} value={sources[file]} onChange={event => {
            setSources({ ...sources, [file]: event.target.value });
            setValidated(false);
            setNotice("");
          }} />
          <div className="button-row">
            <button disabled={busy} onClick={() => void action(async () => {
              const options = await invoke<string[]>("validate_model", { sources });
              setConditions(options);
              setCondition(options.includes(condition) ? condition : options[0]);
              setValidated(true);
              setNotice("Model validated.");
            })}>Validate</button>
            {validated && <select aria-label="Supply condition" value={condition} onChange={event => setCondition(event.target.value)}>
              {conditions.map(name => <option key={name}>{name}</option>)}
            </select>}
            <button className="primary" disabled={busy || active || !validated} onClick={() => void action(async () => {
              const path = await invoke<string>("launch", { sources, condition });
              showRun(path);
              setActive(true);
              setNotice("");
            })}>Run model</button>
          </div>
          {notice && <p className="notice" role="status">{notice}</p>}
          {error && <p className="error" role="alert">{error}</p>}
        </section>

        <section className="workspace" aria-labelledby="viewer-heading">
          <div className="section-heading"><h2 id="viewer-heading">Cell viewer</h2>
            {active && <button disabled={busy || !status || !["building", "running", "converting"].includes(status)} onClick={() => void action(async () => {
              await invoke("stop", { path: runPath });
              setNotice("Stopping run.");
            })}>Stop run</button>}
          </div>
          {progress && active && <progress aria-label="Simulation steps" value={Number(progress[1])} max={Number(progress[2])} />}
          <CellViewer key={runPath} frame={frame} />
          {selected && results && (
            <>
              <div className="timeline">
                <button onClick={() => setPlaying(!playing)}>{playing ? "Pause" : "Play"}</button>
                <input aria-label="Snapshot timeline" type="range" min={0} max={results.snapshots.length - 1} value={index} onChange={event => setIndex(Number(event.target.value))} />
                <output>{selected.time_min.toLocaleString()} min</output>
              </div>
              <Counts data={results} selected={selected} />
            </>
          )}
          <section className="run-details">
            <h2>Run files</h2>
            <label htmlFor="run-path">Run directory</label>
            <div className="button-row">
              <input id="run-path" value={openPath} onChange={event => setOpenPath(event.target.value)} placeholder="/path/to/run" />
              <button disabled={busy || active || !openPath.trim()} onClick={() => void action(async () => {
                await invoke("inspect", { path: openPath });
                showRun(openPath);
              })}>Open run</button>
              {status === "succeeded" && <button onClick={() => void action(async () => {
                await invoke("open_exports", { path: runPath });
              })}>Open VTK exports</button>}
            </div>
            {runPath && <p className="path">{runPath}</p>}
            {inspection && <details><summary>Run log</summary><pre>{inspection.log || "Waiting for engine output…"}</pre></details>}
          </section>
        </section>
      </main>
    </>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
