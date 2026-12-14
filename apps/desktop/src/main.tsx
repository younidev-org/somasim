// Mount the desktop workbench. Feature modules own authoring and simulation state.
import { createRoot } from "react-dom/client";
import { Studio } from "./studio/Studio";
import "./style.css";
import "./studio/studio.css";
import "./project/project.css";
import "./simulation/simulation.css";

// Cancel page zoom without stopping events from reaching the simulation camera.
window.addEventListener("keydown", event => {
  const zoomKey = ["+", "=", "-", "_", "0"].includes(event.key);
  if ((event.ctrlKey || event.metaKey) && zoomKey) event.preventDefault();
}, { capture: true });

window.addEventListener("wheel", event => {
  if (event.ctrlKey || event.metaKey) event.preventDefault();
}, { capture: true, passive: false });

// WebKit can deliver a trackpad pinch as a gesture instead of a wheel event.
for (const type of ["gesturestart", "gesturechange"]) {
  window.addEventListener(type, event => event.preventDefault(), { passive: false });
}

createRoot(document.getElementById("root")!).render(<Studio />);
