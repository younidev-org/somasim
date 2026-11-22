// Plots total cells at the recorded times and shows the selected population counts.

import { useLayoutEffect, useRef } from "react";
import { populationColor } from "../viewer/populationColor";
import type { Results, Snapshot, Theme } from "../types";

export function Counts({ data, selected, theme }: { data: Results; selected: Snapshot; theme: Theme }) {
  const canvas = useRef<HTMLCanvasElement>(null);

  useLayoutEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (!element || !context) return;
    const draw = () => {
      const width = element.clientWidth;
      const height = element.clientHeight;
      if (!width || !height) return;
      const pixelRatio = Math.min(devicePixelRatio, 2);
      element.width = width * pixelRatio;
      element.height = height * pixelRatio;
      context.scale(pixelRatio, pixelRatio);
      const peak = data.snapshots.reduce((max, frame) => Math.max(max, frame.total), 1);
      // Round the vertical scale up to a readable bound and hold it steady during playback.
      const magnitude = 10 ** Math.floor(Math.log10(peak));
      const high = Math.ceil(peak / magnitude) * magnitude;
      const duration = data.snapshots.at(-1)?.time_min ?? 0;
      const left = 42;
      const right = width - 11;
      const top = 12;
      const bottom = height - 34;
      const x = (time: number) => left + (right - left) * time / (duration || 1);
      const y = (total: number) => bottom - (bottom - top) * total / high;
      // Canvas drawing does not inherit CSS colors, so read the same palette as the dock.
      const style = getComputedStyle(element);
      const color = (name: string) => style.getPropertyValue(name).trim();
      context.font = "10px monospace";
      context.fillStyle = color("--muted");
      context.textAlign = "right";
      context.textBaseline = "middle";
      context.strokeStyle = color("--rule");
      const countFormat = new Intl.NumberFormat(undefined, { notation: "compact" });
      const ticks = high === 1 ? [0, 1] : [0, Math.floor(high / 2), high];
      for (const total of ticks) {
        const row = y(total);
        context.fillText(countFormat.format(total), left - 6, row);
        context.beginPath();
        context.moveTo(left, row);
        context.lineTo(right, row);
        context.stroke();
      }
      context.strokeStyle = color("--plot-axis");
      context.beginPath();
      context.moveTo(left, top);
      context.lineTo(left, bottom);
      context.lineTo(right, bottom);
      context.stroke();
      context.textBaseline = "top";
      context.textAlign = "left";
      context.fillText("0", left, bottom + 5);
      if (duration > 0) {
        context.textAlign = "right";
        context.fillText(duration.toLocaleString(), right, bottom + 5);
      }
      context.textAlign = "center";
      context.fillText("Time (min)", (left + right) / 2, bottom + 18);

      context.strokeStyle = color("--plot-guide");
      context.setLineDash([3, 3]);
      context.beginPath();
      context.moveTo(x(selected.time_min), top);
      context.lineTo(x(selected.time_min), bottom);
      context.stroke();
      context.setLineDash([]);
      context.strokeStyle = color("--accent");
      context.lineWidth = 2;
      context.beginPath();
      data.snapshots.forEach((frame, index) => {
        if (index === 0) context.moveTo(x(frame.time_min), y(frame.total));
        else context.lineTo(x(frame.time_min), y(frame.total));
      });
      context.stroke();
      context.fillStyle = color("--accent");
      context.beginPath();
      context.arc(x(selected.time_min), y(selected.total), 3.5, 0, 2 * Math.PI);
      context.fill();
    };
    draw();
    const observer = new ResizeObserver(draw);
    observer.observe(element);
    return () => observer.disconnect();
  }, [data, selected, theme]);

  return (
    <section className="counts">
      <div className="pane-heading">
        <h2>Cell counts</h2><strong>{selected.total.toLocaleString()} total</strong>
      </div>
      <div className="counts-body">
        <canvas ref={canvas} role="img" aria-label="Total cell count over time in minutes"
          data-result-chart="" data-chart-title="Total cell count" data-chart-units="cells" />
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
        <dl className="field-ranges">
          {selected.field_range_um && <div className="field-range">
            <dt>Oxygen range</dt><dd>{selected.field_range_um.map(value => value.toPrecision(3)).join("–")} µM</dd>
          </div>}
          {Object.entries(selected.field_ranges_um ?? {}).map(([name, range]) => (
            <div className="field-range" key={name}>
              <dt>{name} range</dt><dd>{range.map(value => value.toPrecision(3)).join("–")} µM</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}
