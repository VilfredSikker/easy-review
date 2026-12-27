import { defineConfig, mergeConfig, type Plugin } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
import adapter from "@sveltejs/adapter-static";
import tailwindcss from "@tailwindcss/vite";
import { shared } from "./vite.base.ts";

const forceReload = {
  name: "force-full-reload-on-style-changes",
  handleHotUpdate({ file, server }: { file: string; server: { ws: { send: (msg: { type: "full-reload" }) => void } } }) {
    if (/\.css$/.test(file)) {
      server.ws.send({ type: "full-reload" });
      return [];
    }
  },
};

const SVELTE_DIAGNOSTIC = /svelte\.dev\/e\//;

function failOnSvelteWarnings(warnings: string[]): Plugin {
  const warn = console.warn.bind(console);
  console.warn = (...args: unknown[]) => {
    const text = args.map(String).join(" ");
    if (SVELTE_DIAGNOSTIC.test(text)) warnings.push(text);
    warn(...args);
  };
  return {
    name: "er-fail-on-svelte-warnings",
    apply: "build",
    closeBundle: {
      order: "post",
      handler() {
        if (warnings.length > 0) throw new Error(`the build printed ${warnings.length} SvelteKit or Svelte warning(s)`);
      },
    },
  };
}

export default defineConfig(({ command }) => {
  const warnings: string[] = [];
  const building = command === "build";
  return mergeConfig(shared, {
    plugins: [
      ...(building ? [failOnSvelteWarnings(warnings)] : []),
      sveltekit({
        adapter: adapter({ pages: "dist", assets: "dist", fallback: "index.html" }),
        paths: { relative: false },
        onwarn(warning, handle) {
          if (building) warnings.push(`${warning.code}: ${warning.message}`);
          handle(warning);
        },
      }),
      tailwindcss(),
      forceReload,
    ],
    server: {
      port: Number(process.env.VITE_DEV_PORT) || 5183,
      strictPort: true,
    },
  });
});
