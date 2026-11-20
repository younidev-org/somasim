// Use the same population slot colors in the viewer, chart, and placement summary.
const palette = ["#51cbbf", "#eeb37b", "#a8adff", "#f09eae", "#9bd083"];
export const populationColor = (index: number) =>
  palette[index] ?? `hsl(${(index * 137.508) % 360}, 65%, 65%)`;
