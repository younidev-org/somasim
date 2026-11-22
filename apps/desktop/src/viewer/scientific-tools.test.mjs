// Run from the repository root with node apps/desktop/src/viewer/scientific-tools.test.mjs.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const server = await createServer({
  configFile: false,
  root: fileURLToPath(new URL("../../", import.meta.url)),
  optimizeDeps: { noDiscovery: true, include: [] },
  server: { middlewareMode: true, ws: false, watch: null },
});

try {
  const { cellsFromFrame } = await server.ssrLoadModule("/src/viewer/RunDataset.ts");
  const { probeCell, readFieldGradient, measurePoint } = await server.ssrLoadModule("/src/viewer/Probe.ts");
  const { filterCells, defaultCellFilters } = await server.ssrLoadModule("/src/viewer/CellFilters.tsx");
  const { fieldDisplayRange } = await server.ssrLoadModule("/src/viewer/FieldControls.tsx");
  const { default: vtkImageData } = await import("@kitware/vtk.js/Common/DataModel/ImageData.js");
  const { default: vtkDataArray } = await import("@kitware/vtk.js/Common/Core/DataArray.js");

  const cells = cellsFromFrame({ step: 0, time_min: 0, cells: [
    { id: 5, position_um: [0, 0, 0], diameter_um: 1, population: 0, arrested: false },
    { id: 6, position_um: [3, 0, 0], diameter_um: 2, population: 1, arrested: true },
    { id: 7, position_um: [5, 0, 0], diameter_um: 2, population: 1, arrested: true },
  ] });
  const ray = { origin: [-1, 0, 0], direction: [1, 0, 0], length: 10 };
  const region = { shape: "sphere", name: "inside", center_um: [3, 0, 0], radius_um: 1 };
  const visible = filterCells(cells, { population: "1", arrest: "arrested", minDiameter: "2",
    maxDiameter: "2", region: "inside" }, [region]);
  assert.deepEqual(visible, [1]);
  assert.deepEqual(filterCells(cells, { ...defaultCellFilters, minDiameter: "3" }, []), []);
  assert.equal(probeCell(cells, ray)?.id, 5n);
  assert.equal(probeCell(cells, ray, visible)?.id, 6n);
  assert.equal(probeCell(cells, ray, [])?.id, undefined);
  assert.deepEqual(measurePoint(cells, visible, null, 0, 0, ray), [3, 0, 0]);

  const image = vtkImageData.newInstance();
  image.setExtent(1, 3, 4, 5, 0, 0);
  image.setSpacing(2, 3, 4);
  image.getPointData().setScalars(vtkDataArray.newInstance({ values: Float64Array.of(0, 4, 8, 9, 13, 17) }));
  // At the corner, both populated dimensions need one-sided differences. Z has one sample.
  assert.deepEqual(readFieldGradient(image, [1, 4, 0]), [2, 3, 0]);
  assert.deepEqual(readFieldGradient(image, [2, 5, 0]), [2, 3, 0]);
  assert.deepEqual(fieldDisplayRange(image, 0, 2, [0, 30], "slice", ["", ""]), [4, 13]);
  assert.deepEqual(fieldDisplayRange(image, 2, 0, [0, 30], "manual", ["3", "12"]), [3, 12]);
  assert.deepEqual(fieldDisplayRange(image, 2, 0, [0, 30], "manual", ["12", "3"]), [0, 30]);
  assert.deepEqual(fieldDisplayRange(image, 2, 0, [0, 30], "run", ["", ""]), [0, 30]);
  console.log("Viewer filtering, probes, ruler anchors, and field ranges passed.");
} finally {
  await server.close();
}
