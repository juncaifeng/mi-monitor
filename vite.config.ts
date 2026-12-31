import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  esbuild: {
    jsx: "automatic",
    jsxImportSource: "react",
  },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
  build: {
    target: "chrome110",
    cssTarget: "chrome90",
    minify: true,
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL("./index.html", import.meta.url)),
        workbench: fileURLToPath(new URL("./workbench.html", import.meta.url)),
      },
    },
  },
});
