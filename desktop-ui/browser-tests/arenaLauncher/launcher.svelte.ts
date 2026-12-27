import { mount } from "svelte";
import ArenaLauncher from "$lib/components/arena/ArenaLauncher.svelte";
import type { ReviewerRef } from "$lib/types/arena";

const pair = (suffix: string): ReviewerRef[] => [
  { provider_id: "northwind", model_id: `ledger-a${suffix}` },
  { provider_id: "northwind", model_id: `ledger-b${suffix}` },
];

export function mountLauncher(target: HTMLElement) {
  const props = $state({ open: true, onClose: () => {}, preset: pair("") });
  mount(ArenaLauncher, { target, props });
  return {
    movePreset: () => {
      props.preset = pair("");
    },
  };
}
