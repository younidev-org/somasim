// Compare published snapshots at the same physical time. Step indices are local to a run.
import type { Results, Snapshot } from "../types";

export type Metric = {
  label: string;
  unit: "cells" | "µM";
  left: (sample: Snapshot) => number | null | undefined;
  right: (sample: Snapshot) => number | null | undefined;
};

export function sharedMetrics(left: Results, right: Results): Metric[] {
  const metrics: Metric[] = [
    { label: "Total cells", unit: "cells", left: sample => sample.total, right: sample => sample.total },
  ];
  left.populations.forEach((name, index) => {
    const match = right.populations.indexOf(name);
    if (match >= 0) metrics.push({
      label: `Population · ${name}`, unit: "cells",
      left: sample => sample.counts[index], right: sample => sample.counts[match],
    });
  });
  left.measurements?.forEach((definition, index) => {
    const match = right.measurements?.findIndex(entry =>
      entry.label === definition.label && entry.unit === definition.unit) ?? -1;
    if (match >= 0) metrics.push({
      ...definition, left: sample => sample.measurements?.[index], right: sample => sample.measurements?.[match],
    });
  });
  return metrics;
}

export function alignedSamples(left: Results, right: Results, metric: Metric) {
  const rightByTime = new Map(right.snapshots.map(sample => [sample.time_min, sample]));
  return left.snapshots.flatMap(sample => {
    const match = rightByTime.get(sample.time_min);
    if (!match) return [];
    const a = metric.left(sample) ?? null;
    const b = metric.right(match) ?? null;
    return [{ time: sample.time_min, a, b, difference: a === null || b === null ? null : b - a }];
  });
}
