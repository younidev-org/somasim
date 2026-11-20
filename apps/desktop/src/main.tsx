// Mount the desktop workbench. Feature modules own authoring and simulation state.
import { createRoot } from "react-dom/client";
import { Studio } from "./studio/Studio";
import "./style.css";
import "./studio/studio.css";
import "./project/project.css";
import "./simulation/simulation.css";

createRoot(document.getElementById("root")!).render(<Studio />);
