import { defineConfig, searchForWorkspaceRoot, type UserConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath, URL } from "node:url";
import { realpathSync } from "node:fs";

const uiRoot = fileURLToPath(new URL(".", import.meta.url));

export const shared = {
  define: {
    "import.meta.env.VITE_ER_LOG": JSON.stringify(process.env.ER_LOG ?? ""),
    "import.meta.env.VITE_ER_DESKTOP_PROFILE_POLL": JSON.stringify(
      process.env.ER_DESKTOP_PROFILE_POLL ?? "",
    ),
  },
  worker: {
    format: "es",
  },
  resolve: {
    alias: {
      $lib: fileURLToPath(new URL("./src/lib", import.meta.url)),
    },
  },
  clearScreen: false,
  server: {
    fs: {
      allow: [searchForWorkspaceRoot(uiRoot), realpathSync(new URL("./node_modules", import.meta.url))],
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
} satisfies UserConfig;

export default defineConfig({
  ...shared,
  plugins: [svelte(), tailwindcss()],
});
