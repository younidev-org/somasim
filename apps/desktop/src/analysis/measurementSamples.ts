import type { Snapshot } from "../types";

export interface ChartSample {
  step: number;
  time: number;
  x: number;
  values: (number | null)[];
}

export function measurementValue(sample: Snapshot, index: number): number | null {
  const value = sample.measurements?.[index];
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

export function chartSamples(snapshots: Snapshot[], series: number[], horizontal?: number): ChartSample[] {
  const rows: ChartSample[] = [];
  for (const sample of snapshots) {
    const x = horizontal === undefined ? sample.time_min : measurementValue(sample, horizontal);
    const values = series.map(index => measurementValue(sample, index));
    // Both scatter coordinates must come from this same saved snapshot.
    if (x === null || (horizontal !== undefined && values[0] === null)) continue;
    rows.push({ step: sample.step, time: sample.time_min, x, values });
  }
  return rows;
}
