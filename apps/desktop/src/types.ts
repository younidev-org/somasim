// Run and model payloads returned by the shared Rust services.

export type Theme = "light" | "dark";

export type Status = "prepared" | "building" | "built" | "running" | "converting" | "succeeded" | "failed" | "cancelled";

export interface Inspection {
  record: { status: Status; condition: string; error: string | null; steps: number };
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
}

export interface Results {
  /** Normalized by the runtime when opening an older, untagged timeline. */
  schema_version: number;
  populations: string[];
  snapshots: Snapshot[];
}

export interface Frame {
  step: number;
  time_min: number;
  cells: { position_um: [number, number, number]; diameter_um: number; population: number; arrested: boolean }[];
}
