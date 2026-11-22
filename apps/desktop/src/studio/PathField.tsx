// Share native browsing and editable paths across Studio's file operations.
import { useId, useState } from "react";
import { Icon } from "../Icon";
import { studioApi, type FileIntent } from "../studioApi";

export function PathField({ id, label, value, onChange, onPick, intent, current, placeholder, disabled }: {
  id?: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  onPick?: (path: string) => void;
  intent: FileIntent;
  current?: string;
  placeholder?: string;
  disabled?: boolean;
}) {
  const generatedId = useId();
  const inputId = id ?? generatedId;
  const [browsing, setBrowsing] = useState(false);
  const [error, setError] = useState("");

  async function browse() {
    setBrowsing(true);
    setError("");
    try {
      const path = await studioApi.choosePath(intent, value.trim() || current);
      if (path !== null) {
        onChange(path);
        onPick?.(path);
      }
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBrowsing(false);
    }
  }

  return <div className="path-field">
    <label htmlFor={inputId}>{label}</label>
    <div className="path-entry">
      <input id={inputId} value={value} onChange={event => { onChange(event.target.value); setError(""); }}
        placeholder={placeholder} disabled={disabled || browsing} spellCheck={false} />
      <button type="button" onClick={() => void browse()} disabled={disabled || browsing}
        aria-label={`Browse for ${label.toLowerCase()}`}><Icon name="folder" />Browse…</button>
    </div>
    {error && <p className="error" role="alert">{error}</p>}
  </div>;
}
