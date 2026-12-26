import { createContext } from "svelte";
import type { BootSink } from "$lib/devlog/bootLog";
import type { ResourceStore } from "$lib/stores/resourceStore";

export interface BackendDeps {
  resources: ResourceStore;
  log: BootSink;
}

export interface Backend {
  readonly resources: ResourceStore;
  readonly log: BootSink;
  start(): void;
  stop(): void;
}

export const [getBackend, setBackend] = createContext<Backend>();

export function createBackend({ resources, log }: BackendDeps): Backend {
  return {
    resources,
    log,
    start: () => void resources.start(),
    stop: () => resources.stop(),
  };
}
