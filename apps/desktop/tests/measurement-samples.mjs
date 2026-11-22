import assert from "node:assert/strict";
import test from "node:test";
import { chartSamples, measurementValue } from "../src/analysis/measurementSamples.ts";

function snapshot(step, time_min, measurements) {
  return { step, time_min, total: 0, counts: [], arrested: [], measurements };
}

const snapshots = [
  snapshot(0, 0, [0, 0.0000123456]),
  snapshot(4, 1.5, [24, null]),
  snapshot(9, 3.375, [null, 4]),
  snapshot(12, 4.5, [32, 2.5]),
];

test("time charts keep the recorded times, zero values, and missing samples", () => {
  assert.deepEqual(chartSamples(snapshots, [0, 1]), [
    { step: 0, time: 0, x: 0, values: [0, 0.0000123456] },
    { step: 4, time: 1.5, x: 1.5, values: [24, null] },
    { step: 9, time: 3.375, x: 3.375, values: [null, 4] },
    { step: 12, time: 4.5, x: 4.5, values: [32, 2.5] },
  ]);
  assert.equal(measurementValue(snapshot(0, 0), 0), null);
});

test("scatter pairs measurements only when both exist at the same saved step", () => {
  assert.deepEqual(chartSamples(snapshots, [0], 1), [
    { step: 0, time: 0, x: 0.0000123456, values: [0] },
    { step: 12, time: 4.5, x: 2.5, values: [32] },
  ]);
});
