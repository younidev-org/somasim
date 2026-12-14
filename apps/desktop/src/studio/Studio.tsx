// Coordinate the project and run workflows without owning either feature's state.
import { useCallback, useEffect, useState } from "react";
import { ExperimentControls } from "../experiment/ExperimentControls";
import { Icon } from "../Icon";
import somaMark from "../assets/somasim-mark.svg";
import { EditorWorkspace } from "../project/EditorWorkspace";
import { examples } from "../project/examples";
import { ProjectActions } from "../project/ProjectActions";
import { useProject } from "../project/useProject";
import { studioApi } from "../studioApi";
import { RunButtons, RunFiles, RunProgress } from "../simulation/RunControls";
import type { RunStart } from "../simulation/RunControls";
import { SimulationWorkspace } from "../simulation/SimulationWorkspace";
import { useSimulation } from "../simulation/useSimulation";
import { skyboxOptions, useSkybox } from "../viewer/useSkybox";
import type { SkyboxPreset } from "../viewer/useSkybox";
import { ToolbarPopover } from "./ToolbarPopover";
import { useActionFeedback } from "./useActionFeedback";
import { useTheme } from "./useTheme";
import { WorkspaceTabs } from "./WorkspaceTabs";
import type { Workspace } from "./WorkspaceTabs";

export function Studio() {
  const feedback = useActionFeedback();
  const { busy, notice, error, setError, setNotice, perform } = feedback;
  const project = useProject(setError, setNotice);
  const run = useSimulation(setError);
  const { theme, toggleTheme } = useTheme();
  const { skybox, selectSkybox } = useSkybox();
  const [workspace, setWorkspace] = useState<Workspace>("simulation");
  const [editorMounted, setEditorMounted] = useState(false);
  const [modalOpen, setModalOpen] = useState(false);
  const [phase, setPhase] = useState<RunStart>();
  const [workers, setWorkers] = useState<number | "all" | undefined>("all");
  const editing = workspace === "editor";
  const example = examples.find(item => item.id === project.exampleId);
  const modelName = example?.name ?? (project.path.split(/[\\/]/).at(-1) || "Custom model");
  const showingRun = !editing && !run.placement && !!run.inspection;
  const status = phase ?? (!editing && run.placement ? "preview" : run.status ?? (run.active ? "preparing" : "ready"));
  const selected = showingRun ? run.playback.dataset.sample : undefined;
  const canRun = !busy && !run.active && !!project.source.trim();
  const { pause } = run.playback;
  const { loadExample } = project;

  useEffect(() => {
    void perform(() => loadExample(examples[0].id, ""));
  }, [perform, loadExample]);

  const selectWorkspace = useCallback((next: Workspace) => {
    if (next === "editor") {
      setEditorMounted(true);
      pause();
    }
    setWorkspace(next);
  }, [pause]);

  function chooseExample(id: string) {
    if (!id || !project.canReplace()) return;
    void perform(async () => {
      await project.loadExample(id, project.condition);
      run.clearRun();
    });
  }

  function editSource(text: string) {
    project.edit(text);
    run.clearPlacement();
  }

  function selectCondition(id: string) {
    project.setCondition(id);
    run.clearPlacement();
  }

  async function startRun() {
    setPhase(project.validated ? "preparing" : "validating");
    try {
      const condition = project.validated ? project.condition : await project.validate(project.source, project.condition).catch(error => {
        selectWorkspace("editor");
        throw error;
      });
      if (condition === undefined) {
        selectWorkspace("editor");
        return;
      }
      setPhase("preparing");
      selectWorkspace("simulation");
      await run.launch(project.source, condition, workers);
      setNotice("");
    } finally {
      setPhase(undefined);
    }
  }

  function previewPlacement() {
    void perform(async () => {
      const condition = project.validated ? project.condition : await project.validate(project.source, project.condition);
      if (condition === undefined) {
        selectWorkspace("editor");
        return;
      }
      await run.preview(project.source, condition);
      selectWorkspace("simulation");
    });
  }

  const simulationActions = {
    canRun, canPreview: canRun, canOpen: !busy && !run.active,
    onRun: () => void perform(startRun),
    onPreview: previewPlacement,
    onOpen: () => void perform(async () => {
      const path = await studioApi.choosePath("open_run", run.path);
      if (path) await run.openRun(path);
    }),
  };

  return <div className="studio">
    <header>
      <div className="app-toolbar">
        <h1><img className="brand-mark" src={somaMark} alt="" />SomaSim <span className="studio-name">Studio</span></h1>
        <WorkspaceTabs value={workspace} onSelect={selectWorkspace} modalOpen={modalOpen} />
        <ProjectActions project={project} feedback={feedback} onDialogChange={setModalOpen} onDocumentOpened={replaced => {
          if (replaced && !run.active) run.clearRun();
          selectWorkspace("editor");
        }} />
        <ToolbarPopover className="settings" label="Settings" icon="settings">
          <button type="button" aria-label="Dark theme" aria-pressed={theme === "dark"} onClick={toggleTheme}>
            <Icon name={theme === "dark" ? "sun" : "moon"} />{theme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
          </button>
          <label className="skybox-setting">Skybox
            <select value={skybox} aria-label="Skybox" onChange={event => selectSkybox(event.target.value as SkyboxPreset)}>
              {Object.entries(skyboxOptions).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
            </select>
          </label>
        </ToolbarPopover>
        <RunButtons phase={phase} active={run.active} modalOpen={modalOpen}
          canRun={canRun}
          canStop={!busy && run.active && run.status === "running"}
          onRun={simulationActions.onRun} onStop={() => void perform(async () => {
            await run.stop();
            setNotice("Stopping run.");
          })} />
      </div>
      <ExperimentControls project={project} editing={editing} busy={busy} active={run.active} previewing={!!run.placement}
        onExample={chooseExample} workers={workers} onWorkers={setWorkers} onCondition={selectCondition} onClosePreview={run.clearPlacement}
        onValidate={() => void perform(async () => {
          if (await project.validate(project.source, project.condition) !== undefined) setNotice("Model validated.");
        })}
        onPreview={previewPlacement}>
        <RunProgress phase={phase} run={run} />
        <RunFiles run={run} feedback={feedback} hidden={editing} />
      </ExperimentControls>
      {error && !modalOpen && <div className="error message-strip" role="alert">
        <span>{error}</span><button aria-label="Dismiss error" onClick={() => setError("")}>×</button>
      </div>}
      {notice && !error && <div className="notice message-strip" role="status">
        <span>{notice}</span><button aria-label="Dismiss notification" onClick={() => setNotice("")}>×</button>
      </div>}
    </header>
    <main className="workbench">
      <EditorWorkspace project={project} visible={editing} mounted={editorMounted} theme={theme} readOnly={busy} onEdit={editSource} />
      <SimulationWorkspace run={run} visible={!editing} theme={theme} skybox={skybox} onDialogChange={setModalOpen}
        actions={simulationActions} preparing={phase !== undefined}
        modelName={modelName} summary={project.summary}
        exampleDescription={project.dirty ? undefined : example?.description}
        onScreenshotSaved={() => { setError(""); setNotice("Screenshot saved."); }} />
    </main>
    <footer className="status-bar">
      <span role="status" className={`status ${status}`}>{status}</span>
      {showingRun && run.inspection && <span title="Run condition">{run.inspection.record.condition}</span>}
      {showingRun && run.inspection?.record.execution && <span className="worker-count"
        title={`Requested ${run.inspection.record.execution.requested_threads} CPU workers`}>
        {run.inspection.record.execution.effective_threads} CPU {run.inspection.record.execution.effective_threads === 1 ? "worker" : "workers"}
      </span>}
      {selected && <span className="step-readout">Step {selected.step.toLocaleString()}</span>}
    </footer>
  </div>;
}
