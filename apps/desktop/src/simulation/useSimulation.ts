// Supervise the native run and discard replies that belong to a previously viewed run.
import { useEffect, useState } from "react";
import { studioApi } from "../studioApi";
import type { Inspection, PlacementPreview, Results, Status } from "../types";
import { usePlayback } from "./usePlayback";

const finished = (status: Status) => ["succeeded", "failed", "cancelled"].includes(status);

export function useSimulation(reportError: (message: string) => void) {
  const [path, setPath] = useState("");
  const [inspection, setInspection] = useState<Inspection>();
  const [results, setResults] = useState<Results>();
  const [active, setActive] = useState(false);
  const [opening, setOpening] = useState(false);
  const [placement, setPlacement] = useState<PlacementPreview | null>(null);
  const playback = usePlayback(path, results, reportError);
  const status = inspection?.record.status;

  useEffect(() => {
    if (!path) return;
    let current = true;
    let timer: ReturnType<typeof setTimeout>;

    async function inspect() {
      let terminal = false;
      try {
        const next = await studioApi.inspect(path);
        if (!current) return;
        terminal = finished(next.record.status);
        setInspection(next);
        if (next.record.status === "succeeded") {
          const loaded = await studioApi.results(path);
          if (!current) return;
          setResults(loaded);
        }
        setOpening(false);
        if (next.record.error) reportError(next.record.error);
        if (terminal) setActive(false);
        else if (active) timer = setTimeout(inspect, 500);
      } catch (error) {
        if (!current) return;
        reportError(String(error));
        setOpening(false);
        if (terminal) setActive(false);
        else if (active) timer = setTimeout(inspect, 1000);
      }
    }

    void inspect();
    return () => { current = false; clearTimeout(timer); };
  }, [path, active, reportError]);

  function clearPlacement() {
    setPlacement(null);
  }

  function showRun(next: string) {
    clearPlacement();
    if (next === path) return;
    setInspection(undefined);
    setResults(undefined);
    setOpening(true);
    playback.reset();
    setPath(next);
  }

  async function launch(source: string, condition: string, threads?: number | "all") {
    showRun(await studioApi.launch(source, condition, threads));
    setActive(true);
  }

  async function openRun(next: string) {
    setOpening(true);
    try {
      await studioApi.inspect(next);
      if (next === path) setOpening(false);
      showRun(next);
    } catch (error) {
      setOpening(false);
      throw error;
    }
  }

  async function preview(source: string, condition: string) {
    setPlacement(await studioApi.preview(source, condition));
    playback.pause();
  }

  return {
    path, status, active, opening, inspection, results, placement, playback, launch, openRun, preview, clearPlacement,
    stop: () => studioApi.stop(path),
    openExports: () => studioApi.openExports(path),
  };
}

export type SimulationState = ReturnType<typeof useSimulation>;
