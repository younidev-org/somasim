// The desktop bridge keeps Tauri command names and their payloads in one place.
import { invoke } from "@tauri-apps/api/core";
import type { Frame, Inspection, PlaybackAssets, PlacementPreview, Results, Theme, Validation } from "./types";

export type FileIntent = "open_model" | "new_project" | "save_model" | "save_png" | "open_run" | "export_directory";

export const studioApi = {
  choosePath: (intent: FileIntent, current?: string) =>
    invoke<string | null>("choose_path", { intent, current: current || null }),
  copyExports: (path: string, destination: string) => invoke<string>("copy_exports", { path, destination }),
  example: (model: string) => invoke<string>("example", { model }),
  openModel: (path: string) => invoke<string>("open_model", { path }),
  saveCopy: (path: string, source: string) => invoke<void>("save_copy", { path, source }),
  saveModel: (path: string, source: string) => invoke<void>("save_model", { path, source }),
  validate: (source: string) => invoke<Validation>("validate_model", { source }),
  preview: (source: string, condition: string) => invoke<PlacementPreview>("preview_model", { source, condition }),
  launch: (source: string, condition: string, threads?: number | "all") =>
    invoke<string>("launch", { source, condition, threads: threads ?? null }),
  stop: (path: string) => invoke<void>("stop", { path }),
  inspect: (path: string) => invoke<Inspection>("inspect", { path }),
  results: (path: string) => invoke<Results>("results", { path }),
  snapshot: (path: string, step: number) => invoke<Frame>("snapshot", { path, step }),
  playbackAssets: (path: string) => invoke<PlaybackAssets>("playback_assets", { path }),
  playbackDataset: (path: string, step: number, field?: string) =>
    invoke<ArrayBuffer>("playback_dataset", { path, step, field }),
  saveScreenshot: async (path: string, image: Blob, overwrite: boolean) =>
    invoke<"saved" | "exists">("save_screenshot", { path, overwrite, bytes: Array.from(new Uint8Array(await image.arrayBuffer())) }),
  openExports: (path: string) => invoke<void>("open_exports", { path }),
  setWindowTheme: (theme: Theme) => invoke<void>("set_window_theme", { theme }),
};
