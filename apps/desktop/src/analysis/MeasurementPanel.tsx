import { useId, useMemo, useState } from "react";
import type { Results, Snapshot, Theme } from "../types";
import { MeasurementPlot } from "./MeasurementPlot";
import type { PlotMode } from "./MeasurementPlot";
import { chartSamples, measurementValue } from "./measurementSamples";
import type { ChartSample } from "./measurementSamples";
import "./measurements.css";

type Declaration = NonNullable<Results["measurements"]>[number];
type Format = PlotMode | "table";
type PanelProps = { data: Results; selected: Snapshot; theme: Theme; onStep?: (step: number) => void };

function labelWithUnit(measurement: Declaration) {
  return `${measurement.label} (${measurement.unit})`;
}

function selectedValue(selected: Snapshot, index: number, unit: Declaration["unit"]) {
  const value = measurementValue(selected, index);
  return value === null ? "No sample" : `${value} ${value === 1 && unit === "cells" ? "cell" : unit}`;
}

function DeclaredChart({ declaration, index, data, selected, theme, onStep }: PanelProps & {
  declaration: Declaration;
  index: number;
}) {
  const series = useMemo(() => [declaration.label], [declaration.label]);
  const rows = useMemo(() => chartSamples(data.snapshots, [index]), [data.snapshots, index]);
  const value = selectedValue(selected, index, declaration.unit);
  return <figure className="measurement-card">
    <figcaption>
      <h3>{declaration.label}</h3>
      <strong>{value}</strong>
    </figcaption>
    <MeasurementPlot rows={rows} series={series} mode="line" title={declaration.label} detail={value}
      xLabel="Time (min)" yLabel={declaration.unit} yWhole={declaration.unit === "cells"}
      selectedStep={selected.step} selectedTime={selected.time_min} theme={theme} onStep={onStep} />
  </figure>;
}

function SampleTable({ rows, series, unit, selected }: {
  rows: ChartSample[];
  series: string[];
  unit: Declaration["unit"];
  selected: Snapshot;
}) {
  return <div className="measurement-table-scroll" role="region" aria-label="Saved measurement samples" tabIndex={0}>
    <table data-result-table="" data-chart-title="Chart builder · Table" data-chart-units={unit}>
      <caption>Measurements by saved step</caption>
      <thead><tr>
        <th scope="col">Step</th><th scope="col">Time (min)</th>
        {series.map((name, index) => <th scope="col" key={index}>{name} ({unit})</th>)}
      </tr></thead>
      <tbody>{rows.map(row => <tr key={row.step} aria-current={row.step === selected.step || undefined}>
        <th scope="row">{row.step}</th><td>{row.time}</td>
        {row.values.map((value, index) => <td key={index}>{value ?? <span aria-label="No sample">—</span>}</td>)}
      </tr>)}</tbody>
    </table>
  </div>;
}

function ChartBuilder({ declarations, data, selected, theme, onStep }: PanelProps & { declarations: Declaration[] }) {
  const heading = useId();
  const [mode, setMode] = useState<Format>("line");
  const [primary, setPrimary] = useState(0);
  const [horizontal, setHorizontal] = useState(1);
  const [overlays, setOverlays] = useState<number[]>([]);
  const scatter = mode === "scatter" && declarations.length > 1;
  const yIndex = Math.min(primary, declarations.length - 1);
  const xIndex = scatter ? (horizontal === yIndex || horizontal >= declarations.length
    ? declarations.findIndex((_, index) => index !== yIndex) : horizontal) : undefined;
  const vertical = declarations[yIndex];
  const comparison = xIndex === undefined ? undefined : declarations[xIndex];
  const compatible = declarations.map((declaration, index) => ({ declaration, index }))
    .filter(({ declaration, index }) => index !== yIndex && declaration.unit === vertical.unit);
  const series = useMemo(() => scatter ? [yIndex] : [yIndex, ...overlays.filter(index =>
    index !== yIndex && declarations[index]?.unit === vertical.unit)], [scatter, yIndex, overlays, declarations, vertical.unit]);
  const names = useMemo(() => series.map(index => declarations[index].label), [declarations, series]);
  const rows = useMemo(() => chartSamples(data.snapshots, series, xIndex), [data.snapshots, series, xIndex]);

  return <section className="measurement-builder" aria-labelledby={heading}>
    <h3 id={heading}>Chart builder</h3>
    <div className="measurement-builder-controls">
      <label>Format
        <select value={mode} onChange={event => setMode(event.target.value as Format)}>
          <option value="line">Line</option>
          <option value="points">Points</option>
          <option value="bars">Bars</option>
          <option value="table">Table</option>
          <option value="scatter" disabled={declarations.length < 2}>Scatter</option>
        </select>
      </label>
      {scatter && <label>X measurement
        <select value={xIndex} onChange={event => setHorizontal(Number(event.target.value))}>
          {declarations.map((measure, index) => <option key={index} value={index} disabled={index === yIndex}>
            {labelWithUnit(measure)}
          </option>)}
        </select>
      </label>}
      <label>{scatter ? "Y measurement" : "Measurement"}
        <select value={yIndex} onChange={event => setPrimary(Number(event.target.value))}>
          {declarations.map((measure, index) => <option key={index} value={index}>
            {labelWithUnit(measure)}
          </option>)}
        </select>
      </label>
    </div>
    {!scatter && compatible.length > 0 && <fieldset className="measurement-overlays">
      <legend>Overlay measurements ({vertical.unit})</legend>
      {compatible.map(({ declaration, index }) => <label key={index}>
        <input type="checkbox" checked={overlays.includes(index)} onChange={event => {
          const checked = event.target.checked;
          setOverlays(current => checked ? [...current, index] : current.filter(value => value !== index));
        }} />{declaration.label}
      </label>)}
    </fieldset>}
    <ul className="measurement-current" aria-label={`Measurements at step ${selected.step}`}>
      {(xIndex === undefined ? series : [xIndex, ...series]).map(index => <li key={index}>
        {declarations[index].label} <strong>{selectedValue(selected, index, declarations[index].unit)}</strong>
      </li>)}
    </ul>
    {mode === "table" ? <SampleTable rows={rows} series={names} unit={vertical.unit} selected={selected} />
      : <MeasurementPlot rows={rows} series={names} mode={scatter ? "scatter" : mode === "scatter" ? "line" : mode}
        title={comparison ? `${vertical.label} vs ${comparison.label}` : `Chart builder · ${names.join(", ")}`}
        xLabel={comparison ? labelWithUnit(comparison) : "Time (min)"}
        yLabel={comparison ? labelWithUnit(vertical) : vertical.unit}
        xWhole={comparison?.unit === "cells"} yWhole={vertical.unit === "cells"}
        selectedStep={selected.step} selectedTime={selected.time_min} theme={theme} onStep={onStep} />}
  </section>;
}

export function MeasurementPanel(props: PanelProps) {
  const heading = useId();
  const declarations = props.data.measurements;
  if (!declarations?.length) return null;
  return <section className="measurement-panel" aria-labelledby={heading}>
    <h2 className="pane-heading" id={heading}>Measurements</h2>
    <div className="measurement-content">
      <div className="measurement-charts">
        {declarations.map((declaration, index) => <DeclaredChart key={index}
          declaration={declaration} index={index} {...props} />)}
      </div>
      <ChartBuilder {...props} declarations={declarations} />
    </div>
  </section>;
}
