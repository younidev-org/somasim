// Compact line icons for native controls. The surrounding button supplies the accessible name.
const paths = {
  play: "M8 5l12 7-12 7z",
  pause: "M9 5v14m6-14v14",
  stop: "M6 6h12v12H6z",
  replay: "M4 11a8 8 0 1 1 2 7M4 5v6h6",
  previous: "M15 6l-6 6 6 6",
  next: "M9 6l6 6-6 6",
  down: "M6 9l6 6 6-6",
  newFile: "M4 3h10l4 4v14H4zM14 3v5h4M8 14h6m-3-3v6",
  save: "M4 3h13l3 3v15H4zM8 3v6h8V3M8 21v-8h8v8",
  settings: "M3 6h18M8 3v6M3 12h18m-5-3v6M3 18h18m-11-3v6",
  code: "M8 6l-6 6 6 6M16 6l6 6-6 6M14 4l-4 16",
  simulation: "M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3zM4 7.5l8 4.5 8-4.5M12 12v9",
  preview: "M2 12s4-6 10-6 10 6 10 6-4 6-10 6S2 12 2 12zm13 0a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
  outline: "M4 4h16v16H4zM14 4v16M17 8h1m-1 4h1m-1 4h1",
  files: "M4 3h10l4 4v14H4zM14 3v5h4M8 12h6m-6 4h6",
  folder: "M3 7V5h7l2 2h9v4M3 7v12h15l3-8H7l-4 8",
  copy: "M8 8h12v12H8zm8-3V4H4v12h1",
  check: "M5 12l4 4L19 6",
  export: "M12 4v11m-4-4 4 4 4-4M5 16v4h14v-4",
  moon: "M20 14a8 8 0 0 1-10-10 8.5 8.5 0 1 0 10 10z",
  sun: "M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0z",
  fit: "M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5",
} as const;

export function Icon({ name }: { name: keyof typeof paths }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <path d={paths[name]} />
    </svg>
  );
}
