// Keep the playhead and frame request together so playback waits for each snapshot.
import { useCallback, useEffect, useState } from "react";
import type { Results } from "../types";
import { useRunDataset } from "../viewer/useRunDataset";

export function usePlayback(runPath: string, results: Results | undefined, reportError: (message: string) => void) {
  const [index, setIndex] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const selected = results?.snapshots[index];
  const dataset = useRunDataset(runPath, selected, results?.snapshots[index + 1], reportError);
  const { ready } = dataset;
  const loadFailed = !!dataset.loadError;
  const lastIndex = (results?.snapshots.length ?? 1) - 1;
  const duration = results?.snapshots.at(-1)?.time_min;

  useEffect(() => {
    if (!playing) return;
    if (loadFailed || (ready && index >= lastIndex)) {
      setPlaying(false);
      return;
    }
    if (!ready) return;
    const timer = setTimeout(() => setIndex(index + 1), 250 / speed);
    return () => clearTimeout(timer);
  }, [playing, ready, loadFailed, index, lastIndex, speed]);

  const pause = useCallback(() => setPlaying(false), []);

  function reset() {
    pause();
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
    if (loadFailed) {
      dataset.retry();
      return;
    }
    if (index === lastIndex) setIndex(0);
    setPlaying(true);
  }

  const atEnd = lastIndex > 0 && index === lastIndex;
  const label = loadFailed ? "Retry" : playing ? "Pause" : atEnd ? "Replay" : "Play";
  return { dataset, index, selected, lastIndex, duration, label, speed, setSpeed, pause, reset, seek, toggle };
}

export type Playback = ReturnType<typeof usePlayback>;
