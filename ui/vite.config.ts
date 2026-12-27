import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

// The executable embeds these files, so their names always stay the same.
export default defineConfig({
  plugins: [svelte()],
  build: {
    modulePreload: false,
    rollupOptions: {
      output: { entryFileNames: "page.js", assetFileNames: "page.[ext]" },
    },
  },
});
