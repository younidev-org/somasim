import { defineConfig } from "vite";

export default defineConfig({
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          // Separate the WebGL renderer from the app and Three.js primitives.
          if (id.endsWith("/three/build/three.module.js")) return "three-webgl";
          if (id.endsWith("/three/build/three.core.js")) return "three-core";
        },
      },
    },
  },
});
