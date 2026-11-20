// Keep the playhead and frame request together so playback waits for each snapshot.
import { useCallback, useEffect, useState } from "react";
import { studioApi } from "../studioApi";
import type { Frame, Results } from "../types";

export function usePlayback(runPath: string, results: Results | undefined, reportError: (message: string) => void) {
  const [frame, setFrame] = useState<Frame | null>(null);
  const [index, setIndex] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const selected = results?.snapshots[index];
  const step = selected?.step;
  const lastIndex = (results?.snapshots.length ?? 1) - 1;
  const duration = results?.snapshots.at(-1)?.time_min;

  useEffect(() => {
    if (step === undefined) return;
    let current = true;
    studioApi.snapshot(runPath, step)
      .then(data => { if (current) setFrame(data); })
      .catch(error => { if (current) reportError(String(error)); });
    return () => { current = false; };
  }, [runPath, step, reportError]);

  useEffect(() => {
    if (!playing || frame?.step !== step) return;
    if (index >= lastIndex) {
      setPlaying(false);
      return;
    }
    const timer = setTimeout(() => setIndex(index + 1), 250 / speed);
    return () => clearTimeout(timer);
  }, [playing, frame, step, index, lastIndex, speed]);

  const pause = useCallback(() => setPlaying(false), []);

  function reset() {
    pause();
    setFrame(null);
    setIndex(0);
  }

  function seek(next: number) {
    pause();
    setIndex(next);
  }

  function toggle() {
    if (playing) {
      pause();
      return;
    }
    if (index === lastIndex) setIndex(0);
    setPlaying(true);
  }

  const label = playing ? "Pause" : selected && index === lastIndex && lastIndex > 0 ? "Replay" : "Play";
  return { frame, index, selected, lastIndex, duration, label, speed, setSpeed, pause, reset, seek, toggle };
}

export type Playback = ReturnType<typeof usePlayback>;
