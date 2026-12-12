// Run and model payloads returned by the shared Rust services.

export type Theme = "light" | "dark";

export type Status = "prepared" | "building" | "built" | "running" | "converting" | "succeeded" | "failed" | "cancelled";

export interface Inspection {
  record: {
    status: Status;
    condition: string;
    error: string | null;
    steps: number;
    execution?: { requested_threads: number; effective_threads: number; mode: "sequential" | "rayon" };
  };
  log: string;
  timing_report: string | null;
}

export interface Snapshot {
  step: number;
  time_min: number;
  total: number;
  counts: number[];
  arrested: number[];
  field_range_um?: [number, number];
  field_ranges_um?: Record<string, [number, number]>;
  /** Measurements by declaration index. Null means the selected scope supplied no value. */
  measurements?: (number | null)[];
}

export interface Results {
  /** Normalized by the runtime when opening an older, untagged timeline. */
  schema_version: number;
  populations: string[];
  snapshots: Snapshot[];
  measurements?: { label: string; unit: "cells" | "µM" }[];
}

export interface Frame {
  step: number;
  time_min: number;
  cells: { id?: number; position_um: [number, number, number]; diameter_um: number; population: number; arrested: boolean }[];
}

export interface SourceIssue {
  code: string;
  message: string;
  help: string | null;
  span: { start: number; end: number };
  related: { span: { start: number; end: number }; label: string }[];
}

export interface ModelSummary {
  steps: number;
  time_step_min: number;
  founders: number;
}

export type Validation = ({ status: "valid"; conditions: string[] } & ModelSummary) | { status: "invalid"; issues: SourceIssue[] };

export type Region =
  | { shape: "box"; name: string; min_um: [number, number, number]; max_um: [number, number, number] }
  | { shape: "sphere"; name: string; center_um: [number, number, number]; radius_um: number };

export interface PlacementPreview {
  cells: Frame["cells"];
  populations: string[];
  regions: Region[];
}

export interface PlaybackAssets {
  fields: string[];
  regions: Region[];
}
