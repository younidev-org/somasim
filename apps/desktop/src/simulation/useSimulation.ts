// Supervise the native run and discard replies that belong to a previously viewed run.
import { useEffect, useState } from "react";
import { studioApi } from "../studioApi";
import type { Inspection, PlacementPreview, Results, Status } from "../types";
import { usePlayback } from "./usePlayback";

const finished = (status: Status) => ["succeeded", "failed", "cancelled"].includes(status);

export function useSimulation(reportError: (message: string) => void) {
  // A fresh request also reloads a directory that was already open.
  const [request, setRequest] = useState<{ path: string; initial?: Inspection }>();
  const path = request?.path ?? "";
  const [inspection, setInspection] = useState<Inspection>();
  const [results, setResults] = useState<Results>();

  const [opening, setOpening] = useState(false);
  const [placement, setPlacement] = useState<PlacementPreview | null>(null);
  const playback = usePlayback(path, results, reportError);
  const status = inspection?.record.status;
  // Only a locally launched run owns Studio's stop command and blocks new runs.
  const active = !!request && !request.initial && (!status || !finished(status));

  useEffect(() => {
    if (!request) return;
    let current = true;
    let timer: ReturnType<typeof setTimeout>;

    async function inspect(initial?: Inspection) {
      let terminal = false;
      try {
        const next = initial ?? await studioApi.inspect(path);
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
        if (!terminal) timer = setTimeout(inspect, 500);
      } catch (error) {
        if (!current) return;
        reportError(String(error));
        setOpening(false);
        if (!terminal) timer = setTimeout(inspect, 1000);
      }
    }

    void inspect(request.initial);
    return () => { current = false; clearTimeout(timer); };
  }, [path, request, reportError]);

  function clearPlacement() {
    setPlacement(null);
  }

  function clearRun() {
    clearPlacement();
    playback.reset();
    setRequest(undefined);
    setResults(undefined);
    setInspection(undefined);
    setOpening(false);
  }

  async function launch(source: string, condition: string, threads?: number | "all") {
    const next = await studioApi.launch(source, condition, threads);
    clearRun();
    setOpening(true);
    setRequest({ path: next });
  }

  async function openRun(next: string) {
    // Keep the current view intact until the chosen directory has a readable record.
    const initial = await studioApi.inspect(next);
    clearRun();
    setOpening(true);
    setInspection(initial);
    setRequest({ path: next, initial });
  }

  async function preview(source: string, condition: string) {
    setPlacement(await studioApi.preview(source, condition));
    playback.pause();
  }

  return {
    path, status, active, opening, inspection, results, placement, playback, launch, openRun, preview, clearPlacement, clearRun,
    stop: () => studioApi.stop(path),
    openExports: () => studioApi.openExports(path),
  };
}

export type SimulationState = ReturnType<typeof useSimulation>;
