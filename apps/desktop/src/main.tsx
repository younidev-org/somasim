// Studio's Soma editing, run supervision, and saved-result workflow.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { CellViewer } from "./CellViewer";
import { Counts } from "./Counts";
import { Icon } from "./Icon";
import type { Frame, Inspection, Results, Status, Theme } from "./types";
import "./style.css";

const examples = [
  { id: "cell-division", name: "Cell division", description: "Follow one cell as it grows and divides over 120 minutes." },
  { id: "oxygen-spheroid", name: "Oxygen-limited spheroid", description: "Compare growth and arrest in a small tumor colony." },
  { id: "assignment-2", name: "Assignment 2 simulation", description: "Compare tumor growth under normal and reduced oxygen." },
  { id: "assignment-2-no-killing", name: "Assignment 2 without killing", description: "Keep the immune population and disable contact killing." },
  { id: "tumor-spheroid", name: "Tumor spheroid", description: "Compare tumor growth and immune interactions under two oxygen supplies." },
  { id: "renal-tumor", name: "Renal tumor microenvironment", description: "Compare local immune removal and regional oxygen supply." },
  { id: "oxygen-limited-growth", name: "Oxygen-limited growth", description: "Compare growth under two oxygen supplies." },
  { id: "mixed-populations", name: "Mixed populations", description: "Compare the fate of nearby and distant target cells." },
  { id: "tumor-lung", name: "Tumor in lung tissue", description: "Compare growth with and without a regional oxygen source." },
  { id: "bacteria-kidney", name: "Bacteria in kidney tissue", description: "Compare growth with and without a regional nutrient source." },
] as const;

const finished = (status: Status) => ["succeeded", "failed", "cancelled"].includes(status);
const themeKey = "somasim.theme";

// Start with the desktop preference until the user picks a theme in Studio.
function initialTheme(): Theme {
  try {
    const saved = localStorage.getItem(themeKey);
    if (saved === "light" || saved === "dark") return saved;
  } catch {
    // Storage can be unavailable in a restricted webview.
  }
  return matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function toggleDock(panel: HTMLDetailsElement | null) {
  if (!panel) return;
  panel.open = !panel.open;
  if (panel.open) panel.querySelector("input")?.focus();
}

function App() {
  const [theme, setTheme] = useState(initialTheme);
  const [editorOpen, setEditorOpen] = useState(false);
  const [filesOpen, setFilesOpen] = useState(false);
  const editor = useRef<HTMLDetailsElement>(null);
  const files = useRef<HTMLDetailsElement>(null);
  const runButton = useRef<HTMLButtonElement>(null);
  const [source, setSource] = useState("");
  const [exampleId, setExampleId] = useState<string>(examples[0].id);
  const [speed, setSpeed] = useState(1);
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

  function load(source: string) {
    setSource(source);
    setValidated(false);
    setNotice("");
  }

  async function validateSource(input: string) {
    setValidated(false);
    setNotice("");
    const options = await invoke<string[]>("validate_model", { source: input });
    setConditions(options);
    setCondition(previous => options.includes(previous) ? previous : options[0]);
    setValidated(true);
  }

  async function loadExample(model: string) {
    const input = await invoke<string>("example", { model });
    load(input);
    await validateSource(input);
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

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    // Match the native title bar on startup and when the saved preference changes.
    void invoke("set_window_theme", { theme }).catch(error => {
      console.warn("Could not update the native window theme:", error);
    });
  }, [theme]);

  function toggleTheme() {
    const next = theme === "dark" ? "light" : "dark";
    setTheme(next);
    try {
      localStorage.setItem(themeKey, next);
    } catch {
      // The current window still uses the selected theme when persistence is unavailable.
    }
  }

  useEffect(() => {
    function runShortcut(event: KeyboardEvent) {
      // Route the shortcut through the button so validation and busy-state checks agree.
      if (event.key !== "Enter" || !(event.ctrlKey || event.metaKey) || event.altKey
        || event.isComposing || event.repeat || !runButton.current || runButton.current.disabled) return;
      event.preventDefault();
      runButton.current.click();
    }
    window.addEventListener("keydown", runShortcut);
    return () => window.removeEventListener("keydown", runShortcut);
  }, []);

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
  const playback = playing ? "Pause" : selected && index === lastIndex && lastIndex > 0 ? "Replay" : "Play";
  return (
    <div className="studio">
      <header className="app-toolbar">
        <h1>SomaSim Studio</h1>
        <div className="toolbar-docks" role="group" aria-label="Workspace panels">
          <button aria-label="Model editor" title="Model editor" aria-controls="model-editor"
            aria-expanded={editorOpen} onClick={() => toggleDock(editor.current)}>
            <Icon name="code" /><span>Model editor</span>
          </button>
          <button aria-label="Run files" title="Run files" aria-controls="run-files"
            aria-expanded={filesOpen} onClick={() => toggleDock(files.current)}>
            <Icon name="files" /><span>Run files</span>
          </button>
        </div>
        {active && <progress aria-label="Simulation steps" value={progress ? Number(progress[1]) : undefined} max={progress ? Number(progress[2]) : undefined} />}
        <button className="theme-toggle" type="button" aria-label="Dark theme" aria-pressed={theme === "dark"}
          title={theme === "dark" ? "Switch to light theme" : "Switch to dark theme"} onClick={toggleTheme}>
          <Icon name={theme === "dark" ? "sun" : "moon"} /><span>{theme === "dark" ? "Light" : "Dark"}</span>
        </button>
        <div className="run-actions" role="group" aria-label="Simulation commands">
          <button className="stop-command" aria-label="Stop run" title="Stop run"
            disabled={busy || status !== "running"} onClick={() => void action(async () => {
            await invoke("stop", { path: runPath });
            setNotice("Stopping run.");
          })}><Icon name="stop" /><span>Stop run</span></button>
          <button ref={runButton} className="run-command" aria-keyshortcuts="Control+Enter Meta+Enter"
            title={!validated ? "Validate the model to enable running" : "Run model (Ctrl/⌘ + Enter)"}
            disabled={busy || active || !validated} onClick={() => void action(async () => {
            const path = await invoke<string>("launch", { source, condition });
            showRun(path);
            setActive(true);
            setNotice("");
          })}><Icon name="play" />Run model</button>
        </div>
      </header>
      <main className="workbench">
        <aside className="sidebar" aria-label="Simulation controls">
          <section className="panel experiment">
            <h2 className="pane-heading">Experiment</h2>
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
            {validated && conditions.length > 1 && <label className="condition">
              Condition
              <select value={condition} disabled={busy || active} onChange={event => setCondition(event.target.value)}>
                {conditions.map(name => <option key={name}>{name}</option>)}
              </select>
            </label>}
            {!validated && !busy && <p className="description">Validate the model before running it.</p>}
            {notice && <p className="notice" role="status">{notice}</p>}
            {error && <p className="error" role="alert">{error}</p>}
          </section>

          <details id="model-editor" ref={editor} className="panel editor" onToggle={event => setEditorOpen(event.currentTarget.open)}>
            <summary>Model editor</summary>
            <label htmlFor="model-path">Model file</label>
            <input id="model-path" value={modelPath} onChange={event => setModelPath(event.target.value)} placeholder="/path/to/model.soma or project.somaproj" />
            <div className="button-row">
              <button disabled={busy || !modelPath.trim()} onClick={() => void action(async () => {
                load(await invoke<string>("open_model", { path: modelPath }));
                setExampleId("");
              })}><Icon name="folder" />Open</button>
              <button disabled={busy || !modelPath.trim()} onClick={() => void action(async () => {
                await invoke("save_copy", { path: modelPath, source });
                setNotice("Model copy saved.");
              })}><Icon name="copy" />Save as new copy</button>
            </div>
            <textarea aria-label="Soma source" spellCheck={false} disabled={busy} value={source} onChange={event => {
              setSource(event.target.value);
              setValidated(false);
              setNotice("");
            }} />
            <div className="button-row">
              <button disabled={busy} onClick={() => void action(async () => {
                await validateSource(source);
                setNotice("Model validated.");
              })}><Icon name="check" />Validate</button>
              {example && <button disabled={busy} onClick={() => void action(() => loadExample(example.id))}>Reset example</button>}
            </div>
          </details>

          <details id="run-files" ref={files} className="panel run-details" onToggle={event => setFilesOpen(event.currentTarget.open)}>
            <summary>Run files</summary>
            <label htmlFor="run-path">Saved run directory</label>
            <input id="run-path" value={openPath} onChange={event => setOpenPath(event.target.value)} placeholder="/path/to/run" />
            <div className="button-row">
              <button disabled={busy || active || !openPath.trim()} onClick={() => void action(async () => {
                await invoke("inspect", { path: openPath });
                showRun(openPath);
              })}><Icon name="folder" />Open run</button>
              {status === "succeeded" && <button onClick={() => void action(async () => {
                await invoke("open_exports", { path: runPath });
              })}><Icon name="export" />Open VTK exports</button>}
            </div>
            {runPath && <p className="path">{runPath}</p>}
            {inspection?.timing_report && <details><summary>Timing report</summary><pre>{inspection.timing_report}</pre></details>}
            {inspection && <details><summary>Run log</summary><pre>{inspection.log || "Waiting for simulation output…"}</pre></details>}
          </details>
        </aside>

        <section className="workspace" aria-labelledby="viewer-heading">
          <div className="pane-heading">
            <h2 id="viewer-heading">Cell viewer</h2>
            <span className="view-units" title="Position and diameter in micrometers">XYZ · µm</span>
          </div>
          <CellViewer key={runPath} frame={frame} active={active} />
          <div className="timeline" role="group" aria-label="Playback controls">
            <button aria-label="Previous frame" title="Previous frame" disabled={!selected || index === 0} onClick={() => seek(index - 1)}><Icon name="previous" /></button>
            <button className="play" disabled={!selected || lastIndex < 1} onClick={togglePlayback}>
              <Icon name={playback === "Pause" ? "pause" : playback === "Replay" ? "replay" : "play"} />{playback}
            </button>
            <button aria-label="Next frame" title="Next frame" disabled={!selected || index === lastIndex} onClick={() => seek(index + 1)}><Icon name="next" /></button>
            <input aria-label="Snapshot timeline" type="range" min={0} max={lastIndex} value={index} disabled={!selected || lastIndex < 1} onChange={event => seek(Number(event.target.value))} />
            <output>{selected ? `${selected.time_min.toLocaleString()} / ${duration?.toLocaleString()} min` : "— min"}</output>
            <select aria-label="Playback speed" value={speed} disabled={!selected} onChange={event => setSpeed(Number(event.target.value))}>
              <option value={0.5}>0.5×</option><option value={1}>1×</option><option value={2}>2×</option>
            </select>
          </div>
        </section>
        <aside className="result-dock" aria-label="Simulation results">
          {selected && results
            ? <Counts data={results} selected={selected} theme={theme} />
            : <section>
                <h2 className="pane-heading">Cell counts</h2>
                <p className="no-samples">No sampled results.</p>
              </section>}
        </aside>
      </main>
      <footer className="status-bar">
        <span role="status" className={`status ${status ?? ""}`}>{status ?? (active ? "starting" : "ready")}</span>
        {inspection && <span title="Run condition">{inspection.record.condition}</span>}
        {selected && <span className="step-readout">Step {selected.step.toLocaleString()}</span>}
      </footer>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
