// Inspect a sphere surface or field plane using rays transformed by the active vtk.js camera.
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import type { Vector3 } from "@kitware/vtk.js/types";
import type { CellDataset } from "./RunDataset";

export type ProbeMode = "off" | "cell" | "field" | "ruler";
export type CellTarget = { kind: "cell"; id: bigint | null; slot: number };
type FieldTarget = { kind: "field"; node: Vector3 };
export type ProbeTarget = CellTarget | FieldTarget;

export interface PickRay {
  origin: Vector3;
  direction: Vector3;
  length: number;
}

function cellHit(data: CellDataset, ray: PickRay, visible?: number[]) {
  const points = data.polyData.getPoints().getData();
  const diameters = data.polyData.getPointData().getArrayByName("diameter_um")!.getData();
  const [ox, oy, oz] = ray.origin;
  const [dx, dy, dz] = ray.direction;
  let nearest = ray.length;
  let slot = -1;
  for (let index = 0; index < (visible?.length ?? diameters.length); index++) {
    const i = visible?.[index] ?? index;
    const x = points[3 * i] - ox;
    const y = points[3 * i + 1] - oy;
    const z = points[3 * i + 2] - oz;
    const projected = x * dx + y * dy + z * dz;
    const radius = diameters[i] / 2;
    const discriminant = projected ** 2 - x ** 2 - y ** 2 - z ** 2 + radius ** 2;
    if (discriminant < 0) continue;
    const radiusAlongRay = Math.sqrt(discriminant);
    const front = projected - radiusAlongRay;
    const distance = front >= 0 ? front : projected + radiusAlongRay;
    if (distance >= 0 && distance < nearest) {
      nearest = distance;
      slot = i;
    }
  }
  if (slot >= 0) return { slot, distance: nearest };
}

export function probeCell(data: CellDataset, ray: PickRay, visible?: number[]): CellTarget | undefined {
  const hit = cellHit(data, ray, visible);
  if (hit) return { kind: "cell", id: data.ids[hit.slot], slot: hit.slot };
}

function fieldHit(image: ImageData, axis: number, plane: number, ray: PickRay) {
  if (Math.abs(ray.direction[axis]) < 1e-12) return;
  const origin = image.getOrigin();
  const spacing = image.getSpacing();
  const extent = image.getExtent();
  const distance = (origin[axis] + plane * spacing[axis] - ray.origin[axis]) / ray.direction[axis];
  if (distance < 0 || distance > ray.length) return;
  const node = origin.map((start, dim) =>
    Math.round((ray.origin[dim] + distance * ray.direction[dim] - start) / spacing[dim])) as Vector3;
  if (node.some((index, dim) => index < extent[2 * dim] || index > extent[2 * dim + 1])) return;
  return { node, distance };
}

export function probeField(image: ImageData, axis: number, plane: number, ray: PickRay): FieldTarget | undefined {
  const hit = fieldHit(image, axis, plane, ray);
  if (hit) return { kind: "field", node: hit.node };
}

export function readFieldNode(image: ImageData, node: Vector3) {
  const extent = image.getExtent();
  const [width, height] = image.getDimensions();
  if (node.some((index, axis) => index < extent[2 * axis] || index > extent[2 * axis + 1])) return;
  const [i, j, k] = node.map((index, axis) => index - extent[2 * axis]);
  return {
    position: image.getOrigin().map((origin, axis) => origin + node[axis] * image.getSpacing()[axis]) as Vector3,
    value: image.getPointData().getScalars().getData()[i + width * (j + height * k)],
  };
}

/** Centered differences in the interior and one-sided differences on the grid faces, in µM/µm. */
export function readFieldGradient(image: ImageData, node: Vector3): Vector3 | undefined {
  const extent = image.getExtent();
  const spacing = image.getSpacing();
  if (node.some((index, axis) => index < extent[2 * axis] || index > extent[2 * axis + 1])) return;
  return node.map((index, axis) => {
    const low = [...node] as Vector3;
    const high = [...node] as Vector3;
    low[axis] = Math.max(extent[axis * 2], index - 1);
    high[axis] = Math.min(extent[axis * 2 + 1], index + 1);
    if (low[axis] === high[axis]) return 0;
    return (readFieldNode(image, high)!.value - readFieldNode(image, low)!.value) / ((high[axis] - low[axis]) * spacing[axis]);
  }) as Vector3;
}

export function cellPosition(cells: CellDataset, slot: number): Vector3 {
  const points = cells.polyData.getPoints().getData();
  return [points[slot * 3], points[slot * 3 + 1], points[slot * 3 + 2]];
}

/** Snap a ruler endpoint to the center or grid node of the frontmost hit. */
export function measurePoint(cells: CellDataset | null, visible: number[] | undefined, image: ImageData | null,
  axis: number, plane: number, ray: PickRay): Vector3 | undefined {
  const cell = cells && cellHit(cells, ray, visible);
  const field = image && fieldHit(image, axis, plane, ray);
  if (cells && cell && (!field || cell.distance <= field.distance)) return cellPosition(cells, cell.slot);
  if (image && field) return readFieldNode(image, field.node)?.position;
}
