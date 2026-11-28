// Show the available experiment inputs while leaving validation and execution to the controllers.
import type { ReactNode } from "react";
import { Icon } from "../Icon";
import { examples } from "../project/examples";
import type { ProjectState } from "../project/useProject";

export function ExperimentControls({ project, editing, busy, active, previewing, onExample, onCondition, onValidate,
  onPreview, onClosePreview, workers, onWorkers, children }: {
  project: Pick<ProjectState, "exampleId" | "path" | "source" | "validated" | "condition" | "conditions">;
  editing: boolean;
  busy: boolean;
  active: boolean;
  previewing: boolean;
  onExample: (id: string) => void;
  onCondition: (id: string) => void;
  workers?: number | "all";
  onWorkers: (value: number | "all" | undefined) => void;
  onValidate: () => void;
  onPreview: () => void;
  onClosePreview: () => void;
  children: ReactNode;
}) {
  const { exampleId, source, validated, condition, conditions } = project;
  const example = examples.find(item => item.id === exampleId);
  return <div className="experiment-bar" role="group" aria-label="Experiment setup">
    <label className="inline-control" htmlFor="example">Model
      <select id="example" title={example?.description} value={exampleId} disabled={busy || active}
        onChange={event => onExample(event.target.value)}>
        {!example && <option value="">{project.path.split(/[\\/]/).at(-1) || "Custom model"}</option>}
        {examples.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select>
    </label>
    {validated && conditions.length > 1 && <label className="inline-control condition">Condition
      <select value={condition} disabled={busy || active} onChange={event => onCondition(event.target.value)}>
        {conditions.map(name => <option key={name}>{name}</option>)}
      </select>
    </label>}
    {!editing && <label className="inline-control">CPU workers
      <select aria-label="CPU workers" value={workers ?? ""} disabled={busy || active}
        onChange={event => {
          const value = event.target.value;
          onWorkers(value === "all" ? value : value ? Number(value) : undefined);
        }}>
        <option value="all">All available</option>
        <option value="">Model default</option>
        {[1, 2, 4, 8, 16, 32, 64].map(count => <option value={count} key={count}>{count}</option>)}
      </select>
    </label>}
    {editing && <button disabled={busy || !source.trim()} onClick={onValidate}><Icon name="check" />Validate</button>}
    {editing && example && <button disabled={busy} onClick={() => onExample(example.id)}>Reset example</button>}
    <button disabled={busy || active || !source.trim()} onClick={onPreview}><Icon name="preview" />Preview placement</button>
    {!editing && previewing && <button onClick={onClosePreview}>Close preview</button>}
    {children}
  </div>;
}
