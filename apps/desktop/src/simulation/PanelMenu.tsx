// The available panels depend on the current run, while selections belong to the workspace.
import { useEffect, useRef } from "react";

export type ResultPanel = "counts" | "measurements" | "regions" | "placement";

export const panelLabels: Record<ResultPanel, string> = {
  counts: "Cell counts",
  measurements: "Measurements",
  regions: "Named regions",
  placement: "Founder placement",
};

export function PanelMenu({ available, open, onAdd }: {
  available: ResultPanel[];
  open: ResultPanel[];
  onAdd: (panel: ResultPanel) => void;
}) {
  const menu = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    function dismiss(event: PointerEvent) {
      const panel = menu.current;
      if (panel?.open && !panel.contains(event.target as Node)) panel.open = false;
    }
    document.addEventListener("pointerdown", dismiss);
    return () => document.removeEventListener("pointerdown", dismiss);
  }, []);
  return <details className="panel-menu" ref={menu} onKeyDown={event => {
    if (event.key === "Escape" && menu.current?.open) {
      menu.current.open = false;
      menu.current.querySelector("summary")?.focus();
      event.stopPropagation();
    }
  }}>
    <summary aria-label="Add panel" title="Add analysis panel">+ Panel</summary>
    <div className="panel-menu-options">
      {available.length ? available.map(panel => (
        <button type="button" key={panel} disabled={open.includes(panel)} onClick={() => {
          onAdd(panel);
          if (menu.current) {
            menu.current.open = false;
            menu.current.querySelector("summary")?.focus();
          }
        }}>{panelLabels[panel]}</button>
      )) : <p>Run a model or preview placement to add panels.</p>}
    </div>
  </details>;
}
