// Studio's YAML editing, run supervision, and saved-result workflow.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { CellViewer } from "./CellViewer";
import { Counts } from "./Counts";
import type { Frame, Inspection, Results, Sources, Status } from "./types";
import "./style.css";

type Backend = "rust" | "container";

const files = ["environment", "cells", "experiment"] as const;
const examples = [
  { id: "cell-division", name: "Cell division", description: "Follow one cell as it grows and divides over 120 minutes." },
  { id: "tumor-spheroid", name: "Tumor spheroid", description: "Compare tumor growth and arrest under two oxygen supplies." },
] as const;

const finished = (status: Status) => ["succeeded", "failed", "cancelled"].includes(status);

function App() {
  const [sources, setSources] = useState<Sources>({ environment: "", cells: "", experiment: "" });
  const [exampleId, setExampleId] = useState<string>(examples[0].id);
  const [engine, setEngine] = useState<Backend>("rust");
  const [speed, setSpeed] = useState(1);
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

  async function validateSources(input: Sources, backend: Backend) {
    setValidated(false);
    setNotice("");
    const options = await invoke<string[]>("validate_model", { sources: input, engine: backend });
    setConditions(options);
    setCondition(previous => options.includes(previous) ? previous : options[0]);
    setValidated(true);
  }

  async function loadExample(model: string) {
    const input = await invoke<Sources>("example", { model });
    load(input);
    const backend = model === "cell-division" ? "rust" : "container";
    setEngine(backend);
    await validateSources(input, backend);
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
    void action(() => loadExample(examples[0].id));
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

  // Advance only after the selected frame has arrived, including on slow runs.
  const lastIndex = (results?.snapshots.length ?? 1) - 1;
  useEffect(() => {
    if (!playing || frame?.step !== step) return;
    if (index >= lastIndex) {
      setPlaying(false);
      return;
    }
    const timer = setTimeout(() => setIndex(index + 1), 250 / speed);
    return () => clearTimeout(timer);
  }, [playing, frame, step, index, lastIndex, speed]);

  function seek(next: number) {
    setPlaying(false);
    setIndex(next);
  }

  function togglePlayback() {
    if (playing) {
      setPlaying(false);
      return;
    }
    if (index === lastIndex) setIndex(0);
    setPlaying(true);
  }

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
  const example = examples.find(item => item.id === exampleId);
  const duration = results?.snapshots.at(-1)?.time_min;
  return (
    <>
      <header className="app-header">
        <div className="brand"><span className="brand-mark" aria-hidden="true" /><h1>SomaSim Studio</h1></div>
        {status && <span role="status" className={`status ${status}`}>{status}</span>}
      </header>
      <main>
        <aside className="sidebar" aria-label="Simulation controls">
          <section className="panel experiment">
            <h2>Experiment</h2>
            <label htmlFor="example">Built-in example</label>
            <select id="example" value={exampleId} disabled={busy || active} onChange={event => {
              const model = event.target.value;
              setExampleId(model);
              void action(() => loadExample(model));
            }}>
              {!example && <option value="">Custom model</option>}
              {examples.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
            </select>
            {example && <p className="description">{example.description}</p>}
            <label className="condition">
              Backend
              <select aria-label="Backend" value={engine} disabled={busy || active} onChange={event => {
                const backend = event.target.value as Backend;
                setEngine(backend);
                void action(() => validateSources(sources, backend));
              }}>
                <option value="rust">Rust</option>
                <option value="container">BioDynaMo (Podman)</option>
              </select>
            </label>
            {validated && conditions.length > 1 && <label className="condition">
              Condition
              <select value={condition} disabled={active} onChange={event => setCondition(event.target.value)}>
                {conditions.map(name => <option key={name}>{name}</option>)}
              </select>
            </label>}
            <div className="run-actions">
              <button className="primary" disabled={busy || active || !validated} onClick={() => void action(async () => {
                const path = await invoke<string>("launch", { sources, condition, engine });
                showRun(path);
                setActive(true);
                setNotice("");
              })}>Run model</button>
              {active && <button disabled={busy || !status || !["building", "running", "converting"].includes(status)} onClick={() => void action(async () => {
                await invoke("stop", { path: runPath });
                setNotice("Stopping run.");
              })}>Stop run</button>}
            </div>
            {active && <progress aria-label="Simulation steps" value={progress ? Number(progress[1]) : undefined} max={progress ? Number(progress[2]) : undefined} />}
            {!validated && !busy && <p className="description">Validate the model for the selected backend.</p>}
            {notice && <p className="notice" role="status">{notice}</p>}
            {error && <p className="error" role="alert">{error}</p>}
          </section>

          <details className="panel editor">
            <summary>Model editor</summary>
            <label htmlFor="model-path">Model directory</label>
            <input id="model-path" value={modelPath} onChange={event => setModelPath(event.target.value)} placeholder="/path/to/model" />
            <div className="button-row">
              <button disabled={busy || !modelPath.trim()} onClick={() => void action(async () => {
                load(await invoke<Sources>("open_model", { path: modelPath }));
                setExampleId("");
                setEngine("container");
              })}>Open</button>
              <button disabled={busy || !modelPath.trim()} onClick={() => void action(async () => {
                await invoke("save_copy", { path: modelPath, sources });
                setNotice("Model copy saved.");
              })}>Save as new copy</button>
            </div>
            <div className="files" aria-label="Model files">
              {files.map(name => <button key={name} aria-pressed={name === file} onClick={() => setFile(name)}>{name}.yaml</button>)}
            </div>
            <textarea aria-label={`${file}.yaml`} spellCheck={false} disabled={busy} value={sources[file]} onChange={event => {
              setSources({ ...sources, [file]: event.target.value });
              setValidated(false);
              setNotice("");
            }} />
            <div className="button-row">
              <button disabled={busy} onClick={() => void action(async () => {
                await validateSources(sources, engine);
                setNotice("Model validated.");
              })}>Validate</button>
              {example && <button disabled={busy} onClick={() => void action(() => loadExample(example.id))}>Reset example</button>}
            </div>
          </details>

          <details className="panel run-details">
            <summary>Run files</summary>
            <label htmlFor="run-path">Saved run directory</label>
            <input id="run-path" value={openPath} onChange={event => setOpenPath(event.target.value)} placeholder="/path/to/run" />
            <div className="button-row">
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
          </details>
        </aside>

        <section className="workspace" aria-labelledby="viewer-heading">
          <div className="workspace-heading">
            <h2 id="viewer-heading">Cell viewer</h2>
            {inspection && <span className="viewer-condition">{inspection.record.condition}</span>}
          </div>
          <CellViewer key={runPath} frame={frame} active={active} />
          {selected && results && (
            <>
              <div className="timeline">
                <button aria-label="Previous frame" title="Previous frame" disabled={index === 0} onClick={() => seek(index - 1)}>‹</button>
                <button className="play" onClick={togglePlayback}>{playing ? "Pause" : index === lastIndex ? "Replay" : "Play"}</button>
                <button aria-label="Next frame" title="Next frame" disabled={index === lastIndex} onClick={() => seek(index + 1)}>›</button>
                <input aria-label="Snapshot timeline" type="range" min={0} max={lastIndex} value={index} onChange={event => seek(Number(event.target.value))} />
                <output>{selected.time_min.toLocaleString()} / {duration?.toLocaleString()} min</output>
                <select aria-label="Playback speed" value={speed} onChange={event => setSpeed(Number(event.target.value))}>
                  <option value={0.5}>0.5×</option><option value={1}>1×</option><option value={2}>2×</option>
                </select>
              </div>
              <Counts data={results} selected={selected} />
            </>
          )}
        </section>
      </main>
    </>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
