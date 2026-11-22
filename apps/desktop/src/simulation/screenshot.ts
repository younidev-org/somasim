import { populationColor } from "../viewer/populationColor";

type ScreenshotLegend = {
  caption: string;
  populations: { name: string; index: number }[];
  field?: { name: string; location: string; range: [number, number]; colors: readonly (readonly number[])[] };
  regions: string[];
};

function openPng(png: Blob): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    const image = new Image();
    reader.onerror = image.onerror = () => reject(new Error("Could not read the viewport capture."));
    image.onload = () => resolve(image);
    // Installed Studio uses a content policy that allows data URLs for images.
    reader.onload = () => { image.src = String(reader.result); };
    reader.readAsDataURL(png);
  });
}

function tableRows(table: HTMLTableElement) {
  const clip = table.parentElement?.getBoundingClientRect();
  const heading = table.tHead?.getBoundingClientRect();
  return Array.from(table.rows).filter(row => {
    if (!clip || row.parentElement === table.tHead) return true;
    const rect = row.getBoundingClientRect();
    return rect.bottom > Math.max(clip.top, heading?.bottom ?? clip.top) && rect.top < clip.bottom;
  }).map(row => ({
    selected: row.getAttribute("aria-current") === "true",
    cells: Array.from(row.cells, cell => cell.textContent ?? ""),
  }));
}

export async function composeScreenshot(viewport: Blob, legend: ScreenshotLegend, transparent: boolean,
  analysis?: HTMLElement | null): Promise<Blob> {
  const chartSources = Array.from(analysis?.querySelectorAll<HTMLCanvasElement>("canvas[data-result-chart]") ?? []);
  const table = analysis?.querySelector<HTMLTableElement>("table[data-result-table]");
  const rows = table && !table.closest("[hidden]") ? tableRows(table) : [];
  const image = await openPng(viewport);
  const canvas = document.createElement("canvas");
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Could not prepare the screenshot canvas.");

  const ratio = Math.min(devicePixelRatio, 2);
  const pad = 14;
  const rowHeight = 23;
  const viewportWidth = image.naturalWidth / ratio;
  const viewportHeight = image.naturalHeight / ratio;
  const tableColumns = rows[0]?.cells.length ?? 0;
  const width = Math.max(380, viewportWidth, tableColumns * 92) + 2 * pad;
  const contentWidth = width - 2 * pad;
  const columns = contentWidth >= 620 ? 2 : 1;
  const chartWidth = (contentWidth - (columns - 1) * pad) / columns;

  // Determine the legend wrapping at output size so it stays readable on narrow windows.
  context.font = "13px system-ui";
  const entries = legend.populations.map(({ name, index }) => ({ text: name, color: populationColor(index) }));
  legend.regions.forEach(name => entries.push({ text: name, color: "" }));
  let legendX = pad;
  let legendY = 62;
  const legendItems = entries.map(entry => {
    const itemWidth = Math.min(context.measureText(entry.text).width + 30, contentWidth);
    if (legendX + itemWidth > width - pad) {
      legendX = pad;
      legendY += rowHeight;
    }
    const item = { ...entry, x: legendX, y: legendY, width: itemWidth };
    legendX += itemWidth;
    return item;
  });
  const fieldY = entries.length > 0 ? legendY + rowHeight : legendY;
  const viewportY = fieldY + (legend.field ? 48 : 6);
  let nextY = viewportY + viewportHeight + pad;
  let chartRowHeight = 0;
  const charts = chartSources.filter(source => source.width && source.height && !source.closest("[hidden]")).map((source, index) => {
    const column = index % columns;
    if (column === 0 && index > 0) {
      nextY += chartRowHeight + pad;
      chartRowHeight = 0;
    }
    const height = chartWidth * source.height / source.width;
    chartRowHeight = Math.max(chartRowHeight, height + rowHeight);
    return { source, x: pad + column * (chartWidth + pad), y: nextY, height };
  });
  if (charts.length) nextY += chartRowHeight + pad;
  const tableY = nextY;
  const height = tableColumns ? tableY + (rows.length + 1) * rowHeight + pad : nextY;
  canvas.width = Math.ceil(width * ratio);
  canvas.height = Math.ceil(height * ratio);
  context.scale(ratio, ratio);

  const style = getComputedStyle(document.documentElement);
  const color = (name: string) => style.getPropertyValue(name).trim();
  const textColor = transparent ? "#1c2530" : color("--text");
  function text(label: string, x: number, y: number, maxWidth = contentWidth) {
    if (!context) return;
    context.fillStyle = textColor;
    context.fillText(label, x, y, maxWidth);
  }

  if (!transparent) {
    context.fillStyle = color("--sheet");
    context.fillRect(0, 0, width, height);
  }
  context.textBaseline = "top";
  context.font = "600 18px system-ui";
  text("SomaSim Studio", pad, 12);
  context.font = "13px system-ui";
  text(legend.caption, pad, 37);
  for (const entry of legendItems) {
    if (entry.color) {
      context.fillStyle = entry.color;
      context.fillRect(entry.x, entry.y + 2, 11, 11);
      context.strokeStyle = "#0005";
      context.strokeRect(entry.x, entry.y + 2, 11, 11);
    }
    text(entry.text, entry.x + (entry.color ? 16 : 0), entry.y, entry.width - 18);
  }
  if (legend.field) {
    const { name, location, range, colors } = legend.field;
    text(`${name} · ${location}`, pad, fieldY);
    const gradient = context.createLinearGradient(pad, 0, pad + 90, 0);
    colors.forEach((rgb, index) => gradient.addColorStop(index / (colors.length - 1), `rgb(${rgb.join(",")})`));
    context.fillStyle = gradient;
    context.fillRect(pad, fieldY + 24, 90, 10);
    text(`${range[0]} – ${range[1]} µM`, pad + 98, fieldY + 21, contentWidth - 98);
  }
  context.drawImage(image, (width - viewportWidth) / 2, viewportY, viewportWidth, viewportHeight);

  for (const { source, x, y, height: chartHeight } of charts) {
    const detail = source.dataset.chartDetail;
    context.font = "600 13px system-ui";
    text(source.dataset.chartTitle ?? "Measurements", x, y, detail ? chartWidth * 0.54 : chartWidth);
    if (detail) {
      context.font = "12px monospace";
      context.textAlign = "right";
      text(detail, x + chartWidth, y, chartWidth * 0.43);
      context.textAlign = "left";
    }
    context.drawImage(source, x, y + rowHeight, chartWidth, chartHeight);
    context.strokeStyle = color("--line");
    context.strokeRect(x, y + rowHeight, chartWidth, chartHeight);
  }
  if (tableColumns) {
    context.font = "600 13px system-ui";
    text(table?.caption?.textContent ?? "Measurements by saved step", pad, tableY);
    const cellWidth = contentWidth / tableColumns;
    rows.forEach((row, rowIndex) => {
      const y = tableY + (rowIndex + 1) * rowHeight;
      if (rowIndex === 0 || row.selected) {
        context.fillStyle = color(rowIndex === 0 ? "--chrome" : "--active-control");
        context.fillRect(pad, y, contentWidth, rowHeight);
      }
      context.strokeStyle = color("--rule");
      context.beginPath();
      context.moveTo(pad, y + rowHeight);
      context.lineTo(width - pad, y + rowHeight);
      context.stroke();
      context.font = rowIndex === 0 ? "600 12px system-ui" : "12px monospace";
      row.cells.forEach((value, index) => text(value, pad + cellWidth * index + 5, y + 5, cellWidth - 10));
    });
  }

  return new Promise((resolve, reject) => {
    canvas.toBlob(result => result ? resolve(result) : reject(new Error("Could not encode the screenshot as PNG.")), "image/png");
  });
}
