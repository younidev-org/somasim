// Bind timeline controls to sampled frame positions and display physical time separately.
import { Icon } from "../Icon";
import type { Playback } from "./usePlayback";

export function PlaybackControls({ playback }: {
  playback: Pick<Playback, "index" | "selected" | "lastIndex" | "duration" | "label" | "speed" | "seek" | "setSpeed" | "toggle">;
}) {
  const { index, selected, lastIndex, duration, label, speed, seek, setSpeed, toggle } = playback;
  const time = selected ? `${selected.time_min.toLocaleString()} / ${duration?.toLocaleString()} min` : "— min";
  return <div className="timeline" role="group" aria-label="Playback controls">
    <div className="timeline-transport">
      <button aria-label="Previous frame" title="Previous frame" disabled={!selected || index === 0} onClick={() => seek(index - 1)}>
        <Icon name="previous" />
      </button>
      <button className="play" disabled={!selected || (lastIndex < 1 && label !== "Retry")} onClick={toggle}>
        <Icon name={label === "Pause" ? "pause" : label === "Replay" || label === "Retry" ? "replay" : "play"} />{label}
      </button>
      <button aria-label="Next frame" title="Next frame" disabled={!selected || index === lastIndex} onClick={() => seek(index + 1)}>
        <Icon name="next" />
      </button>
    </div>
    <input aria-label="Snapshot timeline" type="range" min={0} max={lastIndex} value={index}
      aria-valuetext={selected ? `Frame ${index + 1} of ${lastIndex + 1}, ${selected.time_min.toLocaleString()} minutes` : undefined}
      disabled={!selected || lastIndex < 1} onChange={event => seek(Number(event.target.value))} />
    <output title={time}>{time}</output>
    <select aria-label="Playback speed" value={speed} disabled={!selected} onChange={event => setSpeed(Number(event.target.value))}>
      <option value={0.5}>0.5×</option><option value={1}>1×</option><option value={2}>2×</option>
    </select>
  </div>;
}
