import { useLayoutEffect, useRef } from "react";
import type { Theme } from "../types";
import { populationRgb } from "../viewer/populationColor";
import type { ChartSample } from "./measurementSamples";

export type PlotMode = "line" | "points" | "bars" | "scatter";

function measurementColor(index: number, theme: Theme): string {
  const channels = populationRgb(index);
  return `rgb(${channels.map(channel => theme === "dark" ? channel : Math.round(channel * 0.53)).join(", ")})`;
}

function ticks(low: number, high: number, whole: boolean) {
  const midpoint = low + (high - low) / 2;
  const middle = whole ? Math.floor(midpoint) : midpoint;
  const values = middle > low && middle < high ? [low, middle, high] : [low, high];
  const labels = values.map(tickText);
  const unique = new Set(labels).size === labels.length;
  return values.map((value, index) => ({ value, label: unique ? labels[index] : value.toString() }));
}

function tickText(value: number) {
  const magnitude = Math.abs(value);
  if (magnitude > 0 && (magnitude < 0.001 || magnitude >= 10000)) return value.toExponential(2);
  return Number(value.toPrecision(4)).toString();
}

function axisRange(low: number, high: number): [number, number] {
  if (low !== high) return [low, high];
  if (low === 0) return [0, 1];
  return low > 0 ? [0, Math.min(high * 2, Number.MAX_VALUE)] : [Math.max(low * 2, -Number.MAX_VALUE), 0];
}

export function MeasurementPlot({
  rows, series, mode, title, detail, xLabel, yLabel, selectedStep, selectedTime, theme,
  xWhole = false, yWhole = false, onStep,
}: {
  rows: ChartSample[];
  series: string[];
  mode: PlotMode;
  title: string;
  detail?: string;
  xLabel: string;
  yLabel: string;
  selectedStep: number;
  selectedTime: number;
  theme: Theme;
  xWhole?: boolean;
  yWhole?: boolean;
  onStep?: (step: number) => void;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const seekAt = useRef<(x: number, y: number) => number | undefined>();
  const legendRows = series.length > 1 ? Math.ceil(series.length / 2) : 0;

  useLayoutEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (!element || !context) return;

    const scatter = mode === "scatter";
    let xMin = rows[0]?.x ?? 0;
    let xMax = xMin;
    let yMin = 0;
    let yMax = 0;
    let hasValues = false;
    let sampleSpacing = Infinity;
    rows.forEach((row, index) => {
      xMin = Math.min(xMin, row.x);
      xMax = Math.max(xMax, row.x);
      if (index > 0 && row.x > rows[index - 1].x) sampleSpacing = Math.min(sampleSpacing, row.x - rows[index - 1].x);
      for (const value of row.values) {
        if (value === null) continue;
        yMin = scatter && !hasValues ? value : Math.min(yMin, value);
        yMax = scatter && !hasValues ? value : Math.max(yMax, value);
        hasValues = true;
      }
    });
    const [xLow, xHigh] = axisRange(xMin, xMax);
    const [yLow, yHigh] = axisRange(yMin, yMax);
    const selected = rows.find(row => row.step === selectedStep);
    const xTicks = ticks(xLow, xHigh, xWhole);
    const yTicks = ticks(yLow, yHigh, yWhole);

    function draw() {
      if (!element || !context) return;
      const width = element.clientWidth;
      const height = element.clientHeight;
      if (!width || !height) return;
      const pixelRatio = Math.min(devicePixelRatio, 2);
      element.width = Math.round(width * pixelRatio);
      element.height = Math.round(height * pixelRatio);
      context.scale(pixelRatio, pixelRatio);

      const style = getComputedStyle(element);
      const color = (name: string) => style.getPropertyValue(name).trim();
      const background = color("--sheet");
      const muted = color("--muted");
      const colors = series.length > 1 ? series.map((_, index) => measurementColor(index, theme)) : [color("--accent")];
      context.fillStyle = background;
      context.fillRect(0, 0, width, height);
      context.font = "11px monospace";

      const left = 25 + Math.max(...yTicks.map(tick => context.measureText(tick.label).width));
      const right = width - 12;
      const top = 12;
      const bottom = height - 38 - legendRows * 16;
      const groupWidth = mode === "bars"
        ? Math.min(28, (right - left) * 0.7 * (sampleSpacing / (xHigh - xLow)))
        : 0;
      const xPadding = Math.max(groupWidth / 2 + 2, 5);
      const x = (value: number) => left + xPadding + (right - left - 2 * xPadding) * ((value - xLow) / (xHigh - xLow));
      const y = (value: number) => bottom - 5 - (bottom - top - 10) * ((value - yLow) / (yHigh - yLow));

      context.textAlign = "right";
      context.textBaseline = "middle";
      context.fillStyle = muted;
      context.strokeStyle = color("--rule");
      for (const { value, label } of yTicks) {
        context.fillText(label, left - 6, y(value));
        context.beginPath();
        context.moveTo(left, y(value));
        context.lineTo(right, y(value));
        context.stroke();
      }
      context.strokeStyle = color("--plot-axis");
      context.beginPath();
      context.moveTo(left, top);
      context.lineTo(left, bottom);
      context.lineTo(right, bottom);
      context.stroke();
      context.save();
      context.translate(10, (top + bottom) / 2);
      context.rotate(-Math.PI / 2);
      context.textAlign = "center";
      context.fillText(yLabel, 0, 0, bottom - top);
      context.restore();

      context.textBaseline = "top";
      xTicks.forEach(({ value, label }, index) => {
        context.textAlign = index === 0 ? "left" : index === xTicks.length - 1 ? "right" : "center";
        context.fillText(label, x(value), bottom + 5, (right - left) / 3);
      });
      context.textAlign = "center";
      context.fillText(xLabel, (left + right) / 2, bottom + 20, right - left);

      context.save();
      context.beginPath();
      context.rect(left, top, right - left, bottom - top);
      context.clip();
      if (!scatter) {
        context.strokeStyle = color("--plot-guide");
        context.setLineDash([3, 3]);
        context.beginPath();
        context.moveTo(x(selectedTime), top);
        context.lineTo(x(selectedTime), bottom);
        context.stroke();
        context.setLineDash([]);
      }

      function point(horizontal: number, value: number, radius: number) {
        if (!context) return;
        context.beginPath();
        context.arc(horizontal, y(value), radius, 0, 2 * Math.PI);
        context.fill();
      }

      const barWidth = groupWidth / series.length;
      const barX = (value: number, index: number) => x(value) + (index + 0.5 - series.length / 2) * barWidth;
      series.forEach((_, index) => {
        context.fillStyle = colors[index];
        context.strokeStyle = colors[index];
        context.lineWidth = 1.5;
        if (mode === "line") {
          let connected = false;
          context.beginPath();
          for (const row of rows) {
            const value = row.values[index];
            if (value === null) {
              connected = false;
              continue;
            }
            if (connected) context.lineTo(x(row.x), y(value));
            else context.moveTo(x(row.x), y(value));
            connected = true;
          }
          context.stroke();
        }
        rows.forEach((row, rowIndex) => {
          const value = row.values[index];
          if (value === null) return;
          if (mode === "bars") {
            context.fillRect(barX(row.x, index) - barWidth * 0.45,
              Math.min(y(value), y(0)), barWidth * 0.9, value === 0 ? 1 : Math.abs(y(0) - y(value)));
          } else if (mode !== "line" ||
            (rows[rowIndex - 1]?.values[index] == null && rows[rowIndex + 1]?.values[index] == null)) {
            point(x(row.x), value, 2);
          }
        });
      });

      selected?.values.forEach((value, index) => {
        if (value === null) return;
        const position = mode === "bars" ? barX(selected.x, index) : x(selected.x);
        context.fillStyle = background;
        point(position, value, 5);
        context.fillStyle = colors[index];
        point(position, value, 3.5);
      });
      context.restore();

      if (!hasValues) {
        context.fillStyle = muted;
        context.textAlign = "center";
        context.textBaseline = "middle";
        context.fillText(scatter ? "No paired samples" : "No measured samples", (left + right) / 2, (top + bottom) / 2);
      }

      if (legendRows > 0) {
        const columnWidth = (width - 24) / 2;
        context.font = "11px system-ui";
        context.textAlign = "left";
        context.textBaseline = "middle";
        series.forEach((name, index) => {
          const column = 12 + index % 2 * columnWidth;
          const row = bottom + 43 + Math.floor(index / 2) * 16;
          context.fillStyle = colors[index];
          context.fillRect(column, row - 3, 10, 6);
          context.fillStyle = muted;
          context.fillText(name, column + 15, row, columnWidth - 18);
        });
      }

      seekAt.current = (pointerX, pointerY) => {
        if (pointerX < left || pointerX > right || pointerY < top || pointerY > bottom) return;
        let nearest: ChartSample | undefined;
        let distance = scatter ? 16 : Infinity;
        for (const sample of rows) {
          const offsetX = pointerX - x(sample.x);
          const value = sample.values[0];
          const offset = scatter && value !== null ? Math.hypot(offsetX, pointerY - y(value)) : Math.abs(offsetX);
          if (offset < distance) {
            distance = offset;
            nearest = sample;
          }
        }
        return nearest?.step;
      };
    }

    draw();
    const observer = new ResizeObserver(draw);
    observer.observe(element);
    return () => observer.disconnect();
  }, [rows, series, mode, xLabel, yLabel, selectedStep, selectedTime, theme, xWhole, yWhole, legendRows]);

  return <canvas ref={canvas} className="measurement-plot"
    style={legendRows ? { height: `calc(15rem + ${legendRows * 16}px)` } : undefined}
    role="img" aria-label={`${title}. X axis ${xLabel}. Y axis ${yLabel}.`}
    data-result-chart="" data-chart-title={title} data-chart-detail={detail}
    data-chart-units={mode === "scatter" ? `${xLabel} × ${yLabel}` : yLabel}
    onClick={onStep ? event => {
      const rect = event.currentTarget.getBoundingClientRect();
      const step = seekAt.current?.(event.clientX - rect.left - event.currentTarget.clientLeft,
        event.clientY - rect.top - event.currentTarget.clientTop);
      if (step !== undefined) onStep(step);
    } : undefined} />;
}
