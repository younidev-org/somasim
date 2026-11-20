import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

export default defineConfig({
  resolve: {
    alias: {
      // Let the dev optimizer convert vtk.js's CommonJS dependencies while both browser
      // builds use the native XML DOM for the vtk.js reader.
      xmlbuilder2: fileURLToPath(new URL("./src/viewer/browserXml.ts", import.meta.url)),
    },
  },
});
