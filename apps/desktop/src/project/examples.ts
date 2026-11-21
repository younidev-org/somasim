// Sources are embedded by Studio's native example command.
export const examples = [
  { id: "cell-division", name: "Cell division", description: "Follow one cell as it grows and divides over 120 minutes." },
  { id: "oxygen-spheroid", name: "Oxygen-limited spheroid", description: "Compare growth and arrest in a small tumor colony." },
  { id: "assignment-2", name: "Assignment 2 simulation", description: "Compare tumor growth under normal and reduced oxygen." },
  { id: "assignment-2-no-killing", name: "Assignment 2 without killing", description: "Keep the immune population and disable contact killing." },
  { id: "tumor-spheroid", name: "Tumor spheroid", description: "Compare tumor growth and immune interactions under two oxygen supplies." },
  { id: "renal-tumor", name: "Renal tumor microenvironment", description: "Compare local immune removal and regional oxygen supply." },
  { id: "oxygen-limited-growth", name: "Oxygen-limited growth", description: "Compare growth under two oxygen supplies." },
  { id: "mixed-populations", name: "Mixed populations", description: "Compare the fate of nearby and distant target cells." },
  { id: "tumor-lung", name: "Tumor in lung tissue", description: "Compare growth with and without a regional oxygen source." },
  { id: "nsclc-4-4-4", name: "NSCLC 4–4–4", description: "Compare a four-population lung tumor model with and without vascular oxygen and glucose replenishment." },
  { id: "bacteria-kidney", name: "Bacteria in kidney tissue", description: "Compare growth with and without a regional nutrient source." },
] as const;
