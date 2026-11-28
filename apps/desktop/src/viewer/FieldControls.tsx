// Show the selected lattice plane using saved grid indices and physical units.
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import { ToolbarPopover } from "../studio/ToolbarPopover";

const axes = ["X", "Y", "Z"];
export const fieldPalettes = {
  soma: { label: "Blue–gold", rgb: [[23, 46, 82], [245, 204, 74]] },
  viridis: { label: "Viridis", rgb: [[68, 1, 84], [59, 82, 139], [33, 145, 140], [94, 201, 98], [253, 231, 37]] },
  gray: { label: "Grayscale", rgb: [[0, 0, 0], [255, 255, 255]] },
} as const;
export type FieldPalette = keyof typeof fieldPalettes;
export type FieldRangeMode = "run" | "slice" | "manual";

export function fieldExtent(image: ImageData | null, axis: number): [number, number] {
  const extent = image?.getExtent();
  return extent ? [extent[axis * 2], extent[axis * 2 + 1]] : [0, 0];
}

function manualBounds([low, high]: [string, string]): [number, number] | undefined {
  const min = Number(low);
  const max = Number(high);
  if (low.trim() && high.trim() && Number.isFinite(min) && Number.isFinite(max) && min < max) return [min, max];
}

export function fieldDisplayRange(image: ImageData | null, axis: number, index: number, runRange: [number, number] | undefined,
  mode: FieldRangeMode, manualRange: [string, string]): [number, number] | undefined {
  const fixed = mode === "manual" ? manualBounds(manualRange) ?? runRange : runRange;
  if (mode !== "slice" && fixed) return fixed;
  if (!image) return;
  const [first, last] = fieldExtent(image, axis);
  if (index < first || index > last) return;
  const dimensions = image.getDimensions();
  const values = image.getPointData().getScalars().getData();
  const strides = [1, dimensions[0], dimensions[0] * dimensions[1]];
  const [inner, outer] = [0, 1, 2].filter(dim => dim !== axis);
  const start = (index - first) * strides[axis];
  let low = Infinity;
  let high = -Infinity;
  for (let row = 0; row < dimensions[outer]; row++) {
    const offset = start + row * strides[outer];
    for (let column = 0; column < dimensions[inner]; column++) {
      const value = values[offset + column * strides[inner]];
      low = Math.min(low, value);
      high = Math.max(high, value);
    }
  }
  if (Number.isFinite(low) && Number.isFinite(high)) return [low, high];
}

export function FieldControls({ fields, field, onField, image, axis, onAxis, index, onIndex, range, regions, showRegions,
  onShowRegions, opacity, onOpacity, palette, onPalette, rangeMode, onRangeMode, manualRange, onManualRange }: {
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
  palette: FieldPalette;
  onPalette: (value: FieldPalette) => void;
  rangeMode: FieldRangeMode;
  onRangeMode: (value: FieldRangeMode) => void;
  manualRange: [string, string];
  onManualRange: (value: [string, string]) => void;
}) {
  if (fields.length === 0 && regions === 0) return null;
  const [first, last] = fieldExtent(image, axis);
  const coordinate = image ? image.getOrigin()[axis] + index * image.getSpacing()[axis] : undefined;
  const scale = range?.map(value => value.toLocaleString(undefined, { maximumSignificantDigits: 7 }));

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
      <output className="slice-position" title={coordinate === undefined ? undefined : `${axes[axis]} = ${coordinate.toLocaleString()} µm`}>
        {coordinate === undefined ? "Loading field…" : `${axes[axis]} = ${coordinate.toLocaleString()} µm`}
      </output>
      <span className="field-scale" aria-label="Concentration scale" style={{ visibility: range ? "visible" : "hidden" }}>
        <span className="field-tick" title={scale?.[0]}>{scale?.[0]}</span>
        <span className="field-ramp" aria-hidden="true" style={{ background: `linear-gradient(90deg, ${
          fieldPalettes[palette].rgb.map(rgb => `rgb(${rgb.join(", ")})`).join(", ")})` }} />
        <span className="field-tick" title={scale ? `${scale[1]} µM` : undefined}>{scale?.[1]} µM</span>
      </span>
      <ToolbarPopover className="field-display-options" label="Field display" icon="settings">
        <div className="field-display-settings">
          <label className="inline-control opacity-control">Opacity
            <input type="range" aria-label="Field opacity" min={0.15} max={1} step={0.01}
              value={opacity} onChange={event => onOpacity(Number(event.target.value))} />
            <output>{Math.round(opacity * 100)}%</output>
          </label>
          <label className="inline-control">Palette
            <select aria-label="Field palette" value={palette} onChange={event => onPalette(event.target.value as FieldPalette)}>
              {Object.entries(fieldPalettes).map(([value, { label }]) => <option key={value} value={value}>{label}</option>)}
            </select>
          </label>
          <label className="inline-control">Range
            <select aria-label="Field range" value={rangeMode} onChange={event => onRangeMode(event.target.value as FieldRangeMode)}>
              <option value="run">Entire run</option><option value="slice">Current slice</option><option value="manual">Manual</option>
            </select>
          </label>
          {rangeMode === "manual" && <>
            <label className="inline-control">Min (µM)
              <input type="number" aria-label="Field minimum" step="any" value={manualRange[0]}
                onChange={event => onManualRange([event.target.value, manualRange[1]])} />
            </label>
            <label className="inline-control">Max (µM)
              <input type="number" aria-label="Field maximum" step="any" value={manualRange[1]}
                onChange={event => onManualRange([manualRange[0], event.target.value])} />
            </label>
            {!manualBounds(manualRange) && <small role="status">Enter increasing bounds to apply a manual range.</small>}
          </>}
        </div>
      </ToolbarPopover>
    </>}
    {regions > 0 && <label className="inline-control">
      <input type="checkbox" checked={showRegions} onChange={event => onShowRegions(event.target.checked)} />
      Show regions
    </label>}
  </div>;
}
