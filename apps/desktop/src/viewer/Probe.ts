// Inspect a sphere surface or field plane using rays transformed by the active vtk.js camera.
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import type { Vector3 } from "@kitware/vtk.js/types";
import type { CellDataset } from "./RunDataset";

export type ProbeMode = "off" | "cell" | "field";
export type ProbeTarget =
  | { kind: "cell"; id: bigint | null; slot: number }
  | { kind: "field"; node: Vector3 };

export interface PickRay {
  origin: Vector3;
  direction: Vector3;
  length: number;
}

export function probeCell(data: CellDataset, ray: PickRay): ProbeTarget | undefined {
  const points = data.polyData.getPoints().getData();
  const diameters = data.polyData.getPointData().getArrayByName("diameter_um")!.getData();
  const [ox, oy, oz] = ray.origin;
  const [dx, dy, dz] = ray.direction;
  let nearest = ray.length;
  let slot = -1;
  for (let i = 0; i < diameters.length; i++) {
    const x = points[3 * i] - ox;
    const y = points[3 * i + 1] - oy;
    const z = points[3 * i + 2] - oz;
    const projected = x * dx + y * dy + z * dz;
    const radius = diameters[i] / 2;
    const discriminant = projected ** 2 - x ** 2 - y ** 2 - z ** 2 + radius ** 2;
    if (discriminant < 0) continue;
    const distance = projected - Math.sqrt(discriminant);
    if (distance >= 0 && distance < nearest) {
      nearest = distance;
      slot = i;
    }
  }
  return slot < 0 ? undefined : { kind: "cell", id: data.ids[slot], slot };
}

export function probeField(image: ImageData, axis: number, plane: number, ray: PickRay): ProbeTarget | undefined {
  if (Math.abs(ray.direction[axis]) < 1e-12) return;
  const origin = image.getOrigin();
  const spacing = image.getSpacing();
  const extent = image.getExtent();
  const distance = (origin[axis] + plane * spacing[axis] - ray.origin[axis]) / ray.direction[axis];
  if (distance < 0 || distance > ray.length) return;
  const node = origin.map((start, dim) =>
    Math.round((ray.origin[dim] + distance * ray.direction[dim] - start) / spacing[dim])) as Vector3;
  if (node.some((index, dim) => index < extent[2 * dim] || index > extent[2 * dim + 1])) return;
  return { kind: "field", node };
}

export function readFieldNode(image: ImageData, node: Vector3) {
  const extent = image.getExtent();
  const [width, height] = image.getDimensions();
  if (node.some((index, axis) => index < extent[2 * axis] || index > extent[2 * axis + 1])) return;
  const [i, j, k] = node.map((index, axis) => index - extent[2 * axis]);
  return {
    position: image.getOrigin().map((origin, axis) => origin + node[axis] * image.getSpacing()[axis]),
    value: image.getPointData().getScalars().getData()[i + width * (j + height * k)],
  };
}
