import { defineConfig, searchForWorkspaceRoot } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
import adapter from "@sveltejs/adapter-static";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath, URL } from "node:url";
import { realpathSync } from "node:fs";

const uiRoot = fileURLToPath(new URL(".", import.meta.url));

const forceReload = {
  name: "force-full-reload-on-style-changes",
  handleHotUpdate({ file, server }: { file: string; server: { ws: { send: (msg: { type: "full-reload" }) => void } } }) {
    if (/\.css$/.test(file)) {
      server.ws.send({ type: "full-reload" });
      return [];
    }
  },
};

export default defineConfig({
  define: {
    "import.meta.env.VITE_ER_LOG": JSON.stringify(process.env.ER_LOG ?? ""),
    "import.meta.env.VITE_ER_DESKTOP_PROFILE_POLL": JSON.stringify(
      process.env.ER_DESKTOP_PROFILE_POLL ?? "",
    ),
  },
  plugins: [
    sveltekit({
      adapter: adapter({ pages: "dist", assets: "dist", fallback: "index.html" }),
      alias: { $lib: "src/lib" },
    }),
    tailwindcss(),
    forceReload,
  ],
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
    port: Number(process.env.VITE_DEV_PORT) || 5183,
    strictPort: true,
    fs: {
      allow: [searchForWorkspaceRoot(uiRoot), realpathSync(new URL("./node_modules", import.meta.url))],
    },
  },
  envPrefix: ["VITE_", "TAURI_"],
});
