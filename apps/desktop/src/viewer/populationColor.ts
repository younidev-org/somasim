// Share the palette between WebGL glyphs and population swatches.
const palette = [[81, 203, 191], [238, 179, 123], [168, 173, 255], [240, 158, 174], [155, 208, 131]];

export function populationRgb(index: number): number[] {
  if (palette[index]) return palette[index];
  const hue = (index * 137.508) % 360;
  // Match the 65% saturation and 65% lightness used for extra populations.
  return [0, 8, 4].map(offset => {
    const sector = (offset + hue / 30) % 12;
    return Math.round(255 * (0.65 - 0.2275 * Math.max(-1, Math.min(sector - 3, 9 - sector, 1))));
  });
}

export const populationColor = (index: number) => `rgb(${populationRgb(index).join(", ")})`;
