// File controls share one dialog so open, create, and save-as use the same path workflow.
import { useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { PathField } from "../studio/PathField";
import type { ActionFeedback } from "../studio/useActionFeedback";
import type { ProjectState } from "./useProject";

const fileActions = {
  new: { label: "New project", submit: "Create project", icon: "newFile", intent: "new_project", notice: "Project created." },
  open: { label: "Open model", submit: "Open", icon: "folder", intent: "open_model", notice: "Model opened." },
  copy: { label: "Save as", submit: "Save copy", icon: "copy", intent: "save_model", notice: "Model copy saved." },
} as const;

type FileAction = keyof typeof fileActions;

export function ProjectActions({ project, feedback, onDocumentOpened, onDialogChange }: {
  project: ProjectState;
  feedback: ActionFeedback;
  onDocumentOpened: (replaced: boolean) => void;
  onDialogChange: (open: boolean) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [action, setAction] = useState<FileAction | null>(null);
  const [destination, setDestination] = useState("");
  const { busy, error, perform, setError, setNotice } = feedback;
  const file = fileActions[action ?? "open"];

  useLayoutEffect(() => {
    if (!action) return;
    dialog.current?.showModal();
    dialog.current?.querySelector("input")?.select();
  }, [action]);

  function openDialog(next: FileAction) {
    setError("");
    setAction(next);
    setDestination(next === "open" ? project.path : "");
    onDialogChange(true);
  }

  function closeDialog() {
    dialog.current?.close();
    setAction(null);
    setError("");
    onDialogChange(false);
  }

  function save() {
    if (!project.path) {
      openDialog("copy");
      return;
    }
    void perform(async () => {
      await project.save();
      setNotice("Model saved.");
    });
  }

  async function submit(path: string) {
    if (!action) return;
    if (action === "copy") {
      await project.saveCopy(path);
      closeDialog();
      onDocumentOpened(false);
    } else {
      if (!project.canReplace()) return;
      const text = await (action === "open" ? project.open(path) : project.create(path));
      closeDialog();
      onDocumentOpened(true);
      if (await project.validate(text, project.condition) === undefined) return;
    }
    setNotice(file.notice);
  }

  return <>
    <div className="file-actions" role="group" aria-label="Project commands">
      <button aria-label="New project" title="New project" disabled={busy} onClick={() => openDialog("new")}>
        <Icon name="newFile" /><span>New</span>
      </button>
      <button aria-label="Open model" title="Open model" disabled={busy} onClick={() => openDialog("open")}>
        <Icon name="folder" /><span>Open</span>
      </button>
      <button aria-label="Save" title="Save model" disabled={busy || !project.dirty} onClick={save}>
        <Icon name="save" /><span>Save</span>
      </button>
      <button aria-label="Save as" title="Save as" disabled={busy} onClick={() => openDialog("copy")}>
        <Icon name="copy" /><span>Save as</span>
      </button>
    </div>
    <dialog ref={dialog} className="file-dialog" aria-labelledby="file-dialog-heading"
      onCancel={event => { event.preventDefault(); if (!busy) closeDialog(); }}>
      <form onSubmit={event => {
        event.preventDefault();
        if (!busy && destination.trim()) void perform(() => submit(destination.trim()));
      }}>
        <h2 id="file-dialog-heading"><Icon name={file.icon} />{file.label}</h2>
        {action === "new" && <p className="description">Start a .somaproj with the cell division example.</p>}
        {action && <PathField id="model-path" label={action === "open" ? "Model file" : "Destination file"}
          value={destination} onChange={setDestination}
          onPick={path => void perform(() => submit(path))} intent={file.intent} current={project.path}
          placeholder={action === "new" ? "project.somaproj" : ".soma or .somaproj path"} disabled={busy} />}
        {action && error && <p className="error" role="alert">{error}</p>}
        <div className="button-row">
          <button type="button" onClick={closeDialog} disabled={busy}>Cancel</button>
          <button type="submit" disabled={busy || !destination.trim()}>{file.submit}</button>
        </div>
      </form>
    </dialog>
  </>;
}
