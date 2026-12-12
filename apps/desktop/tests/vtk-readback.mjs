// Exercise the same readers Studio uses against a completed run and ParaView's scalar digests.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const [run, report] = process.argv.slice(2);
const readJson = async path => JSON.parse(await readFile(path, "utf8"));
const readBytes = async path => {
  const bytes = await readFile(path);
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
};
const index = await readJson(join(run, "results/index.json"));
const resolved = await readJson(join(run, "resolved.json"));
const reference = await readJson(report);
const server = await createServer({
  // Node readback uses vtk.js's Node XML parser. The packaged smoke test covers the browser DOM.
  configFile: false,
  root: fileURLToPath(new URL("../", import.meta.url)),
  optimizeDeps: { noDiscovery: true, include: [] },
  server: { middlewareMode: true, ws: false, watch: null },
});
try {
  const { readCells, readField } = await server.ssrLoadModule("/src/viewer/RunDataset.ts");
  const { probeCell, probeField, readFieldNode } = await server.ssrLoadModule("/src/viewer/Probe.ts");
  const { DatasetCache } = await server.ssrLoadModule("/src/viewer/DatasetCache.ts");
  const cache = new DatasetCache(10, 2);
  let loads = 0;
  const read = async () => ({ data: ++loads, bytes: 5 });
  const pending = cache.load("0", read);
  assert.equal(cache.load("0", read), pending);
  assert.equal(await pending, 1);
  await cache.load("1", read);
  assert.equal(await cache.load("0", read), 1);
  await cache.load("2", read);
  assert.equal(await cache.load("1", read), 4);
  for (const sample of index.snapshots) {
    const saved = await readJson(join(run, "results", `${sample.step}.json`));
    const cells = readCells(await readBytes(join(run, "vtk", `cells-${sample.step}.vtp`)), sample);
    const { ids, polyData } = cells;
    const points = polyData.getPoints().getData();
    const pointData = polyData.getPointData();
    const population = pointData.getArrayByName("population").getData();
    const arrested = pointData.getArrayByName("arrested").getData();
    const diameters = pointData.getArrayByName("diameter_um").getData();
    assert.equal(polyData.getNumberOfPoints(), sample.total);
    const counts = index.populations.map(() => 0);
    const arrestCounts = index.populations.map(() => 0);
    saved.cells.forEach((cell, slot) => {
      assert.equal(ids[slot], BigInt(cell.id));
      assert.deepEqual(Array.from(points.subarray(3 * slot, 3 * slot + 3)), cell.position_um);
      assert.equal(diameters[slot], cell.diameter_um);
      assert.equal(population[slot], cell.population);
      assert.equal(arrested[slot], Number(cell.arrested));
      counts[cell.population]++;
      arrestCounts[cell.population] += arrested[slot];
    });
    assert.deepEqual(counts, sample.counts);
    assert.deepEqual(arrestCounts, sample.arrested);
    for (const field of resolved.fields.filter(field => field.active)) {
      const fieldFile = join(run, "vtk", `field-${field.name}-${sample.step}.vti`);
      const bytes = await readBytes(fieldFile);
      const vtkField = readField(bytes, field.name, sample);
      if (sample.step === 0) {
        assert.throws(() => readField(bytes, field.name, { ...sample, time_min: 1 }), /does not match/);
      }
      assert.deepEqual(vtkField.getDimensions(), Array(3).fill(field.resolution));
      assert.deepEqual(vtkField.getOrigin(), Array(3).fill(resolved.bounds_um[0]));
      assert.deepEqual(vtkField.getSpacing(), Array(3).fill(field.spacing_um));
      const scalars = vtkField.getPointData().getScalars().getData();
      const raw = Buffer.alloc(8 * scalars.length);
      scalars.forEach((value, slot) => raw.writeDoubleLE(value, slot * 8));
      assert.equal(createHash("sha256").update(raw).digest("hex"), reference[field.name][sample.step]);
      if (field.name === "tracer" && sample.step === 0) {
        const cell = probeCell(cells, { origin: [2.3, 2, 7], direction: [0, 0, -1], length: 7 });
        assert.equal(cell.id, 1n);
        const match = probeField(vtkField, 0, 1, { origin: [-1, 2, 3], direction: [1, 0, 0], length: 6 });
        assert.deepEqual(match.node, [1, 2, 3]);
        assert.deepEqual(readFieldNode(vtkField, match.node), { position: [1, 2, 3], value: 8 });
      }
    }
  }
  // Keep future large IDs intact despite vtk.js's narrowing of integer arrays.
  const sample = index.snapshots[0];
  const source = (await readFile(join(run, "vtk", `cells-${sample.step}.vtp`), "utf8"));
  const expected = 2n ** 53n + 1n;
  const updated = source.replace(/(<DataArray\b[^>]*Name="cell_id"[^>]*>)([^<]+)/, (_, tag, data) => {
    const raw = Buffer.from(data, "base64");
    raw.writeBigInt64LE(expected, 8);
    return tag + raw.toString("base64");
  });
  assert.equal(readCells(new TextEncoder().encode(updated).buffer, sample).ids[0], expected);
  console.log(`vtk.js matched ${index.snapshots.length} sampled cell frames and all exported field nodes.`);
} finally {
  await server.close();
}
