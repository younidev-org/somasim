import { useRef, useState } from "react";
import { Icon } from "../Icon";
import { PathField } from "../studio/PathField";
import { studioApi } from "../studioApi";

export function ScreenshotDialog({ enabled, hasAnalysis, pause, capture, onDialogChange, onSaved }: {
  enabled: boolean;
  hasAnalysis: boolean;
  pause: () => void;
  capture: (analysis: boolean, transparent: boolean) => Promise<Blob>;
  onDialogChange: (open: boolean) => void;
  onSaved: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [path, setPath] = useState("");
  const [includeAnalysis, setIncludeAnalysis] = useState(false);
  const [transparent, setTransparent] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [pending, setPending] = useState<Blob>();
  const analysis = hasAnalysis && includeAnalysis;

  function open() {
    pause();
    setPath("");
    setError("");
    setPending(undefined);
    dialog.current?.showModal();
    onDialogChange(true);
  }

  async function save(overwrite: boolean, destination = path.trim()) {
    if (saving || !destination) return;
    setSaving(true);
    setError("");
    try {
      const image = overwrite ? pending : await capture(analysis, !analysis && transparent);
      if (!image) throw new Error("The screenshot is no longer available.");
      const status = await studioApi.saveScreenshot(destination, image, overwrite);
      if (status === "exists") setPending(image);
      else {
        setPending(undefined);
        dialog.current?.close();
        onSaved();
      }
    } catch (error) {
      setError(String(error));
    } finally {
      setSaving(false);
    }
  }

  return <>
    <button type="button" className="screenshot-button" disabled={!enabled} onClick={open}>
      <Icon name="export" />Save PNG
    </button>
    <dialog ref={dialog} className="file-dialog screenshot-dialog" aria-labelledby="screenshot-heading"
      onClose={() => onDialogChange(false)} onCancel={event => { if (saving) event.preventDefault(); }}>
      <form onSubmit={event => { event.preventDefault(); if (!pending) void save(false); }}>
        <h2 id="screenshot-heading"><Icon name="export" />Save screenshot</h2>
        <label className="inline-control">Include
          <select value={analysis ? "analysis" : "viewport"} disabled={saving}
            onChange={event => { setIncludeAnalysis(event.target.value === "analysis"); setPending(undefined); }}>
            <option value="viewport">Viewport</option>
            <option value="analysis" disabled={!hasAnalysis}>Viewport and analysis</option>
          </select>
        </label>
        <label className="inline-control">
          <input type="checkbox" checked={!analysis && transparent} disabled={saving || analysis}
            onChange={event => { setTransparent(event.target.checked); setPending(undefined); }} />Transparent background
        </label>
        <PathField id="screenshot-path" label="PNG file" value={path} intent="save_png" disabled={saving}
          onChange={value => { setPath(value); setPending(undefined); }}
          onPick={value => void save(false, value)} placeholder="Path to a new .png file" />
        {error && <p className="error" role="alert">{error}</p>}
        {pending && <p className="description" role="status">A file already exists at this path. Replace it with this screenshot?</p>}
        <div className="button-row">
          <button type="button" disabled={saving} onClick={() => dialog.current?.close()}>Cancel</button>
          {pending
            ? <button type="button" disabled={saving} onClick={() => void save(true)}>{saving ? "Saving…" : "Replace PNG"}</button>
            : <button type="submit" disabled={saving || !path.trim()}>{saving ? "Saving…" : "Save PNG"}</button>}
        </div>
      </form>
    </dialog>
  </>;
}
