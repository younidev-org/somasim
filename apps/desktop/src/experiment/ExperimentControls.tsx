// Show the available experiment inputs while leaving validation and execution to the controllers.
import type { ReactNode } from "react";
import { Icon } from "../Icon";
import { examples } from "../project/examples";
import type { ProjectState } from "../project/useProject";

export function ExperimentControls({ project, editing, busy, active, previewing, onExample, onCondition, onValidate,
  onPreview, onClosePreview, children }: {
  project: Pick<ProjectState, "exampleId" | "source" | "validated" | "condition" | "conditions">;
  editing: boolean;
  busy: boolean;
  active: boolean;
  previewing: boolean;
  onExample: (id: string) => void;
  onCondition: (id: string) => void;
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
        {!example && <option value="">Custom model</option>}
        {examples.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select>
    </label>
    {validated && conditions.length > 1 && <label className="inline-control condition">Condition
      <select value={condition} disabled={busy || active} onChange={event => onCondition(event.target.value)}>
        {conditions.map(name => <option key={name}>{name}</option>)}
      </select>
    </label>}
    {editing && <button disabled={busy || !source.trim()} onClick={onValidate}><Icon name="check" />Validate</button>}
    {editing && example && <button disabled={busy} onClick={() => onExample(example.id)}>Reset example</button>}
    <button disabled={busy || active || !validated} onClick={onPreview}>Preview placement</button>
    {!editing && previewing && <button onClick={onClosePreview}>Close preview</button>}
    {children}
  </div>;
}
