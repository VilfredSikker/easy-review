import type { Preview } from "@storybook/svelte";

import "@fontsource/dm-sans/400.css";
import "@fontsource/dm-sans/500.css";
import "@fontsource/dm-sans/600.css";
import "@fontsource/dm-sans/700.css";
import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/jetbrains-mono/500.css";

import "../src/app.css";
import TestContexts from "../src/lib/testing/TestContexts.svelte";

const preview: Preview = {
  decorators: [() => ({ Component: TestContexts })],
  parameters: {
    backgrounds: {
      default: "app",
      values: [
        { name: "app", value: "#0a0a0a" },
        { name: "rail", value: "#0c0c0c" },
        { name: "card", value: "#141414" },
      ],
    },
    layout: "fullscreen",
    controls: { matchers: { color: /(background|color)$/i, date: /Date$/i } },
  },
};

export default preview;
