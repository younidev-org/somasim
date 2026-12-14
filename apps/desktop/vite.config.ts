import { fileURLToPath } from "node:url";
import { defineConfig, searchForWorkspaceRoot } from "vite";

export default defineConfig({
  server: {
    // Dev mode reads the same generated catalog embedded by the production build.
    fs: { allow: [searchForWorkspaceRoot(process.cwd()), fileURLToPath(new URL("../../crates/language/src/editor-tokens.json", import.meta.url))] },
  },
  build: {
    // Monaco loads with the editor workspace on demand. Its current minified
    // bundle is about 2.7 MB, so keep a 3 MB ceiling to catch furt
    // her growth.
    chunkSizeWarningLimit: 3000,
  },
  resolve: {
    alias: {
      // Let the dev optimizer convert vtk.js's CommonJS dependencies while both browser
      // builds use the native XML DOM for the vtk.js reader.
      xmlbuilder2: fileURLToPath(new URL("./src/viewer/browserXml.ts", import.meta.url)),
    },
  },
});
