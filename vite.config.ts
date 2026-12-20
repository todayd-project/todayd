import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react(), tailwindcss()],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    // 2b. the page compiled as the server starts, not at the window's first
    //     request: `tauri dev` starts this server, then builds the app, and
    //     its window waited black 2 to 3.5 s for the first compile (0.3 s
    //     with this; measured 2026-12-17). The stylesheet is named too: its
    //     first Tailwind pass is a second of that, and the entry's warm-up
    //     doesn't reach it.
    warmup: { clientFiles: ["./src/main.tsx", "./src/index.css"] },
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching the Rust side (`src-tauri`, `core`
      //    and the workspace's `target`), and the journals kept in the repo
      //    for development: a save there would reload the page.
      ignored: ["**/src-tauri/**", "**/core/**", "**/target/**", "**/My Journal/**", "**/test-journal/**", "**/desktop-2/**"],
    },
  },
}));
