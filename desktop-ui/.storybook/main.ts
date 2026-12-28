import type { StorybookConfig } from "@storybook/svelte-vite";
import { fileURLToPath, URL } from "node:url";
import type { PluginOption } from "vite";

const isKit = (plugin: PluginOption): boolean =>
  typeof plugin === "object" && plugin !== null && !Array.isArray(plugin) && "name" in plugin && plugin.name.includes("sveltekit");

const config: StorybookConfig = {
  stories: ["../src/**/*.stories.@(ts|svelte)"],
  addons: [],
  framework: {
    name: "@storybook/svelte-vite",
    options: {
      builder: { viteConfigPath: fileURLToPath(new URL("../vite.base.ts", import.meta.url)) },
    },
  },
  typescript: { check: false },
  viteFinal: async (viteConfig) => {
    viteConfig.plugins = ((viteConfig.plugins ?? []).flat(Infinity) as PluginOption[]).filter((plugin) => !isKit(plugin));
    return viteConfig;
  },
};

export default config;
