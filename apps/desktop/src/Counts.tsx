// Plots total cells at the recorded times and shows the selected population counts.

import { useEffect, useRef } from "react";
import { populationColor } from "./CellViewer";
import type { Results, Snapshot } from "./types";

export function Counts({ data, selected }: { data: Results; selected: Snapshot }) {
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (!element || !context) return;
    const draw = () => {
      const width = element.clientWidth;
      const height = element.clientHeight;
      const pixelRatio = Math.min(devicePixelRatio, 2);
      element.width = width * pixelRatio;
      element.height = height * pixelRatio;
      context.scale(pixelRatio, pixelRatio);
      const high = data.snapshots.reduce((max, frame) => Math.max(max, frame.total), 1);
      const duration = data.snapshots.at(-1)?.time_min || 1;
      const x = (time: number) => 8 + (width - 16) * time / duration;
      const y = (total: number) => height - 10 - (height - 20) * total / high;
      context.strokeStyle = "#294254";
      context.beginPath();
      context.moveTo(8, height - 10);
      context.lineTo(width - 8, height - 10);
      context.stroke();
      context.strokeStyle = "#62d3c7";
      context.lineWidth = 2;
      context.beginPath();
      data.snapshots.forEach((frame, index) => {
        if (index === 0) context.moveTo(x(frame.time_min), y(frame.total));
        else context.lineTo(x(frame.time_min), y(frame.total));
      });
      context.stroke();
      context.fillStyle = "#f2e9dc";
      context.beginPath();
      context.arc(x(selected.time_min), y(selected.total), 4, 0, 2 * Math.PI);
      context.fill();
    };
    const observer = new ResizeObserver(draw);
    observer.observe(element);
    return () => observer.disconnect();
  }, [data, selected]);

  return (
    <section className="counts">
      <div className="section-heading">
        <h2>Cell counts</h2><strong>{selected.total.toLocaleString()} total</strong>
      </div>
      <canvas ref={canvas} aria-label="Total cell count over simulation time" />
      <div className="chart-time"><span>0 min</span><span>{data.snapshots.at(-1)?.time_min.toLocaleString()} min</span></div>
      <table>
        <thead><tr><th scope="col">Population</th><th scope="col">Cells</th><th scope="col">Arrested</th></tr></thead>
        <tbody>{data.populations.map((name, index) => (
          <tr key={name}>
            <th scope="row"><span className="swatch" style={{ background: populationColor(index) }} />{name}</th>
            <td>{selected.counts[index].toLocaleString()}</td>
            <td>{selected.arrested[index].toLocaleString()}</td>
          </tr>
        ))}</tbody>
      </table>
      {selected.field_range_um && (
        <p className="field-range">
          Oxygen range {selected.field_range_um.map(value => value.toPrecision(3)).join("–")} µM
        </p>
      )}
      {Object.entries(selected.field_ranges_um ?? {}).map(([name, range]) => (
        <p className="field-range" key={name}>
          {name} range {range.map(value => value.toPrecision(3)).join("–")} µM
        </p>
      ))}
    </section>
  );
}
