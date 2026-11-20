// Show the selected lattice plane using saved grid indices and physical units.
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";

const axes = ["X", "Y", "Z"];

export function fieldExtent(image: ImageData | null, axis: number): [number, number] {
  const extent = image?.getExtent();
  return extent ? [extent[axis * 2], extent[axis * 2 + 1]] : [0, 0];
}

export function FieldControls({ fields, field, onField, image, axis, onAxis, index, onIndex, range, regions, showRegions,
  onShowRegions, opacity, onOpacity }: {
  fields: string[];
  field: string;
  onField: (value: string) => void;
  image: ImageData | null;
  axis: number;
  onAxis: (value: number) => void;
  index: number;
  onIndex: (value: number) => void;
  range?: [number, number];
  regions: number;
  showRegions: boolean;
  onShowRegions: (value: boolean) => void;
  opacity: number;
  onOpacity: (value: number) => void;
}) {
  if (fields.length === 0 && regions === 0) return null;
  const [first, last] = fieldExtent(image, axis);
  const coordinate = image ? image.getOrigin()[axis] + index * image.getSpacing()[axis] : undefined;

  return <div className="field-controls" role="group" aria-label="Scientific overlays">
    {fields.length > 0 && <label className="inline-control">Field
      <select aria-label="Scalar field" value={field} onChange={event => onField(event.target.value)}>
        <option value="">Off</option>
        {fields.map(name => <option key={name}>{name}</option>)}
      </select>
    </label>}
    {field && <>
      <label className="inline-control">Plane
        <select aria-label="Slice axis" value={axis} onChange={event => onAxis(Number(event.target.value))}>
          {axes.map((name, index) => <option value={index} key={name}>{name}</option>)}
        </select>
      </label>
      <input type="range" aria-label="Slice index" min={first} max={last} value={image ? index : first}
        disabled={!image || first === last} onChange={event => onIndex(Number(event.target.value))} />
      <output className="slice-position">
        {coordinate === undefined ? "Loading field…" : `${axes[axis]} = ${coordinate.toLocaleString()} µm`}
      </output>
      {range && <span className="field-scale" title="Concentration scale across the entire run">
        {range[0].toLocaleString()} <span className="field-ramp" aria-hidden="true" /> {range[1].toLocaleString()} µM
      </span>}
      <label className="inline-control opacity-control">Opacity
        <input type="range" aria-label="Field opacity" min={0.15} max={1} step={0.01}
          value={opacity} onChange={event => onOpacity(Number(event.target.value))} />
      </label>
    </>}
    {regions > 0 && <label className="inline-control">
      <input type="checkbox" checked={showRegions} onChange={event => onShowRegions(event.target.checked)} />
      Show regions
    </label>}
  </div>;
}
