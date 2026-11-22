import type { Region } from "../types";
import type { CellDataset } from "./RunDataset";

export const defaultCellFilters = {
  population: "", arrest: "", minDiameter: "", maxDiameter: "", region: "",
};

/** Keep the original point slots so picking and exact IDs refer to the displayed cells. */
export function filterCells(cells: CellDataset | null, filters: typeof defaultCellFilters, regions: Region[]) {
  if (!cells || Object.values(filters).every(value => !value)) return;
  const region = regions.find(region => region.name === filters.region);
  const points = cells.polyData.getPoints().getData();
  const pointData = cells.polyData.getPointData();
  const populations = pointData.getArrayByName("population")!.getData();
  const arrests = pointData.getArrayByName("arrested")!.getData();
  const diameters = pointData.getArrayByName("diameter_um")!.getData();
  const population = filters.population === "" ? undefined : Number(filters.population);
  const min = filters.minDiameter ? Number(filters.minDiameter) : -Infinity;
  const max = filters.maxDiameter ? Number(filters.maxDiameter) : Infinity;
  const visible: number[] = [];
  for (let slot = 0; slot < diameters.length; slot++) {
    if (population !== undefined && populations[slot] !== population) continue;
    if (filters.arrest && Boolean(arrests[slot]) !== (filters.arrest === "arrested")) continue;
    if (diameters[slot] < min || diameters[slot] > max) continue;
    if (region?.shape === "box" && !region.min_um.every((low, axis) =>
      points[3 * slot + axis] >= low && points[3 * slot + axis] <= region.max_um[axis])) continue;
    if (region?.shape === "sphere") {
      const [x, y, z] = region.center_um;
      const squaredDistance = (points[3 * slot] - x) ** 2 + (points[3 * slot + 1] - y) ** 2 + (points[3 * slot + 2] - z) ** 2;
      if (squaredDistance > region.radius_um ** 2) continue;
    }
    visible.push(slot);
  }
  return visible.length === diameters.length ? undefined : visible;
}

export function CellFilters({ filters, onChange, populations, regions, count, visible }: {
  filters: typeof defaultCellFilters;
  onChange: (value: typeof defaultCellFilters) => void;
  populations: string[];
  regions: Region[];
  count: number;
  visible: number;
}) {
  function update(key: keyof typeof defaultCellFilters, value: string) { onChange({ ...filters, [key]: value }); }
  return <details className="viewer-filters">
    <summary>Cell filters</summary>
    <div className="viewer-filter-panel" role="group" aria-label="Cell filters">
      <label>Population
        <select value={filters.population} onChange={event => update("population", event.target.value)}>
          <option value="">All populations</option>
          {populations.map((name, slot) => <option value={slot} key={name}>{name}</option>)}
        </select>
      </label>
      <label>Cell state
        <select value={filters.arrest} onChange={event => update("arrest", event.target.value)}>
          <option value="">All states</option><option value="active">Active</option><option value="arrested">Arrested</option>
        </select>
      </label>
      <label>Min diameter (µm)
        <input type="number" min="0" step="any" value={filters.minDiameter}
          onChange={event => update("minDiameter", event.target.value)} />
      </label>
      <label>Max diameter (µm)
        <input type="number" min="0" step="any" value={filters.maxDiameter}
          onChange={event => update("maxDiameter", event.target.value)} />
      </label>
      {regions.length > 0 && <label className="filter-region">Region (cell center)
        <select value={filters.region} onChange={event => update("region", event.target.value)}>
          <option value="">All locations</option>
          {regions.map(region => <option key={region.name}>{region.name}</option>)}
        </select>
      </label>}
      <output className="filter-visible">{visible.toLocaleString()} of {count.toLocaleString()} visible</output>
      <button type="button" onClick={() => onChange(defaultCellFilters)}>Reset filters</button>
    </div>
  </details>;
}
