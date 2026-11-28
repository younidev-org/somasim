// Hide the workspace without remounting Monaco, which preserves the document's undo history.
import { lazy, Suspense, useEffect, useState } from "react";
import { Icon } from "../Icon";
import type { Theme } from "../types";
import type { ProjectState } from "./useProject";

const ProjectEditor = lazy(() => import("./ProjectEditor"));
const wideEditor = "(min-width: 761px)";

export function EditorWorkspace({ project, visible, mounted, theme, readOnly, onEdit }: {
  project: Pick<ProjectState, "path" | "dirty" | "issues" | "validated" | "source">;
  visible: boolean;
  mounted: boolean;
  theme: Theme;
  readOnly: boolean;
  onEdit: (text: string) => void;
}) {
  const { path, dirty, issues, validated, source } = project;
  const [wide, setWide] = useState(() => window.matchMedia(wideEditor).matches);
  const [outlinePreference, setOutlinePreference] = useState<boolean>();
  const outlineOpen = outlinePreference ?? wide;

  useEffect(() => {
    const layout = window.matchMedia(wideEditor);
    const resize = () => setWide(layout.matches);
    layout.addEventListener("change", resize);
    return () => layout.removeEventListener("change", resize);
  }, []);
  return <section className="workspace source-workspace" id="editor-workspace" role="tabpanel"
    aria-labelledby="editor-tab" hidden={!visible}>
    <div className="pane-heading source-heading">
      <h2 title={path || undefined}><Icon name="files" />
        <span>{path ? path.split(/[\\/]/).at(-1) : "model.soma"}</span>
      </h2>
      <div className="document-status">
        {dirty && <span className="unsaved">Unsaved changes</span>}
        <span>{issues.length > 0 ? `${issues.length} ${issues.length === 1 ? "error" : "errors"}`
          : validated ? "Validated" : "Not validated"}</span>
        <button type="button" className="outline-command" aria-label="Model outline" aria-controls="model-outline"
          aria-expanded={outlineOpen} onClick={() => setOutlinePreference(!outlineOpen)}>
          <Icon name="outline" /><span>Outline</span>
        </button>
      </div>
    </div>
    {mounted && <Suspense fallback={<p className="no-samples">Loading editor…</p>}>
      <ProjectEditor source={source} issues={issues} theme={theme} readOnly={readOnly} outlineOpen={outlineOpen} onChange={onEdit} />
    </Suspense>}
  </section>;
}
