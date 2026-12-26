import { createContext } from "svelte";
import type { ResourceStore } from "$lib/stores/resourceStore";

export interface BackendDeps {
  resources: ResourceStore;
}

export interface Backend {
  readonly resources: ResourceStore;
  start(): void;
  stop(): void;
}

export const [getBackend, setBackend] = createContext<Backend>();

export function createBackend({ resources }: BackendDeps): Backend {
  return {
    resources,
    start: () => void resources.start(),
    stop: () => resources.stop(),
  };
}
