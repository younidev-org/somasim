// Own focus and shortcuts for the two persistent workspaces.
import { useEffect, useRef } from "react";
import { Icon } from "../Icon";

const tabs = [
  { id: "simulation", label: "Simulation", icon: "simulation", key: "1" },
  { id: "editor", label: "Editor", icon: "code", key: "2" },
] as const;

export type Workspace = typeof tabs[number]["id"];

function otherWorkspace(value: Workspace): Workspace {
  return value === "editor" ? "simulation" : "editor";
}

export function WorkspaceTabs({ value, onSelect, modalOpen }: {
  value: Workspace;
  onSelect: (value: Workspace) => void;
  modalOpen: boolean;
}) {
  const buttons = useRef<Partial<Record<Workspace, HTMLButtonElement | null>>>({});

  useEffect(() => {
    function navigate(event: KeyboardEvent) {
      if (modalOpen || !event.altKey || event.ctrlKey || event.metaKey || event.shiftKey
        || event.isComposing || event.repeat) return;
      const next = tabs.find(tab => tab.key === event.key || `Digit${tab.key}` === event.code)?.id
        ?? (event.key === "ArrowLeft" || event.key === "ArrowRight" ? otherWorkspace(value) : undefined);
      if (!next) return;
      // Capture Alt+Arrow before Monaco can handle it as an editor command.
      event.preventDefault();
      event.stopPropagation();
      onSelect(next);
      buttons.current[next]?.focus();
    }
    window.addEventListener("keydown", navigate, true);
    return () => window.removeEventListener("keydown", navigate, true);
  }, [value, onSelect, modalOpen]);

  return <div className="workspace-tabs" role="tablist" aria-label="Workspace" onKeyDown={event => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const next = event.key === "Home" ? "simulation" : event.key === "End" ? "editor"
      : event.key === "ArrowLeft" || event.key === "ArrowRight" ? otherWorkspace(value) : undefined;
    if (!next) return;
    event.preventDefault();
    onSelect(next);
    buttons.current[next]?.focus();
  }}>
    {tabs.map(tab => <button key={tab.id} type="button"
      ref={button => { buttons.current[tab.id] = button; }}
      id={`${tab.id}-tab`} role="tab" aria-label={tab.label}
      aria-controls={`${tab.id}-workspace`} aria-selected={tab.id === value}
      tabIndex={tab.id === value ? 0 : -1}
      aria-keyshortcuts={`Alt+${tab.key}`} title={`${tab.label} (Alt+${tab.key})`}
      onClick={() => onSelect(tab.id)}>
      <Icon name={tab.icon} /><span>{tab.label}</span><kbd>Alt+{tab.key}</kbd>
    </button>)}
  </div>;
}
