// Keep the last complete frame visible while the requested step loads from disk.
import { useEffect, useMemo, useState } from "react";
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import { studioApi } from "../studioApi";
import type { PlaybackAssets, Snapshot } from "../types";
import { DatasetCache } from "./DatasetCache";
import { cellsFromFrame, readCells, readField } from "./RunDataset";
import type { CellDataset } from "./RunDataset";

const emptyAssets: PlaybackAssets = { fields: [], regions: [] };
const cacheBytesPerLayer = 32 * 1024 * 1024;
const nearbySamples = 4;

function datasetSource(path: string) {
  const cells = new DatasetCache<CellDataset>(cacheBytesPerLayer, nearbySamples);
  const fields = new DatasetCache<ImageData>(cacheBytesPerLayer, nearbySamples);

  async function load(sample: Snapshot, field: string) {
    const cellTask = cells.load(String(sample.step), async () => {
      const bytes = await studioApi.playbackDataset(path, sample.step);
      const data = bytes.byteLength ? readCells(bytes, sample) : cellsFromFrame(await studioApi.snapshot(path, sample.step));
      return { data, bytes: Math.max(bytes.byteLength, sample.total * 64) };
    });
    const fieldTask = field ? fields.load(`${field}:${sample.step}`, async () => {
      const bytes = await studioApi.playbackDataset(path, sample.step, field);
      return { data: readField(bytes, field, sample), bytes: bytes.byteLength };
    }) : null;
    const [frame, slice] = await Promise.all([cellTask, fieldTask]);
    return { path, sample, field, frame, slice };
  }

  return { load };
}

type LoadedFrame = Awaited<ReturnType<ReturnType<typeof datasetSource>["load"]>>;

export function useRunDataset(path: string, sample: Snapshot | undefined, next: Snapshot | undefined,
  reportError: (message: string) => void) {
  const [assets, setAssets] = useState<{ path: string; data: PlaybackAssets }>();
  const [choice, setChoice] = useState({ path: "", field: "" });
  const [loaded, setLoaded] = useState<LoadedFrame>();
  const [failed, setFailed] = useState<{ path: string; step: number; field: string; message: string }>();
  const hasSample = sample !== undefined;
  // Reopening the same directory invalidates decoded samples and field metadata.
  const source = useMemo(() => datasetSource(path), [path, hasSample]);
  const field = choice.path === path ? choice.field : "";
  const displayed = hasSample && loaded?.path === path ? loaded : undefined;
  const ready = !!displayed && displayed.sample.step === sample?.step && displayed.field === field;
  const loadError = hasSample && failed?.path === path && failed.step === sample.step && failed.field === field
    ? failed.message : undefined;
  const loading = hasSample && !ready && !loadError;
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (!hasSample) {
      setLoaded(undefined);
      setFailed(undefined);
      setAssets(undefined);
      setChoice({ path: "", field: "" });
      return;
    }
    if (!path) return;
    let current = true;
    studioApi.playbackAssets(path)
      .then(data => { if (current) setAssets({ path, data }); })
      .catch(error => { if (current) reportError(String(error)); });
    return () => { current = false; };
  }, [path, hasSample, reportError]);

  useEffect(() => {
    if (!path || !sample || ready) return;
    let current = true;
    setFailed(undefined);
    source.load(sample, field)
      .then(frame => { if (current) setLoaded(frame); })
      .catch(error => {
        if (!current) return;
        setFailed({ path, step: sample.step, field, message: String(error) || "Snapshot unavailable." });
      });
    return () => { current = false; };
  }, [path, sample, field, ready, source, attempt]);

  useEffect(() => {
    if (!ready || !next) return;
    // Let the just-loaded frame paint before requesting its neighbor.
    const idle = requestAnimationFrame(() => { void source.load(next, field).catch(() => {}); });
    return () => cancelAnimationFrame(idle);
  }, [ready, next, source, field]);

  return {
    frame: displayed?.frame ?? null,
    slice: displayed?.field === field ? displayed?.slice ?? null : null,
    sample: displayed?.sample,
    ready, loading, field, loadError,
    retry: () => setAttempt(previous => previous + 1),
    available: assets?.path === path ? assets.data : emptyAssets,
    selectField: (field: string) => setChoice({ path, field }),
  };
}
