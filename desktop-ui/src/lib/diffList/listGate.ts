import { createContext } from "svelte";
import { SvelteSet, createSubscriber } from "svelte/reactivity";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { resourceKeyId, type ResourceStore } from "$lib/stores/resourceStore";

const NO_KEYS: readonly ResourceKey[] = [];

export class ListGate {
  #held = new Map<string, unknown>();
  #pass = new Map<string, unknown>();
  #wasShown = false;
  #passFor = "";
  readonly #holding = new SvelteSet<string>();
  readonly #trackers = new Map<string, () => void>();

  constructor(
    private readonly resources: Pick<ResourceStore, "read">,
    private readonly shown: () => boolean,
    private readonly listKeys: () => readonly ResourceKey[] = () => NO_KEYS,
  ) {}

  get held(): number {
    return this.#holding.size;
  }

  get visible(): boolean {
    return this.shown();
  }

  keys(): readonly ResourceKey[] {
    return this.listKeys();
  }

  read(key: ResourceKey): Versioned<Resource> | undefined {
    const id = `key:${resourceKeyId(key)}`;
    if (!this.#visible()) return this.#held.get(id) as Versioned<Resource> | undefined;
    this.#track(id);
    const value = this.resources.read(key);
    this.#pass.set(id, value);
    return value;
  }

  hold<T>(name: string, value: () => T): T {
    const id = `value:${name}`;
    if (this.#visible()) {
      const current = value();
      this.#pass.set(id, current);
      return current;
    }
    if (this.#held.has(id)) return this.#held.get(id) as T;
    const first = value();
    this.#held.set(id, first);
    return first;
  }

  #visible(): boolean {
    const shown = this.shown();
    if (shown) {
      const keys = this.listKeys().map(resourceKeyId).join("\0");
      if (!this.#wasShown || keys !== this.#passFor) this.#pass = new Map();
      this.#passFor = keys;
    }
    if (!shown && this.#wasShown) this.#held = this.#pass;
    this.#wasShown = shown;
    return shown;
  }

  #track(id: string): void {
    let track = this.#trackers.get(id);
    if (!track) {
      track = createSubscriber(() => {
        let live = true;
        queueMicrotask(() => {
          if (live) this.#holding.add(id);
        });
        return () => {
          live = false;
          this.#holding.delete(id);
          if (this.#trackers.get(id) === track) this.#trackers.delete(id);
        };
      });
      this.#trackers.set(id, track);
    }
    track();
  }
}

export const [getListGate, setListGate] = createContext<ListGate>();
