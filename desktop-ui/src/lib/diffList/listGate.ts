import { createContext } from "svelte";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { resourceKeyId, type ResourceStore } from "$lib/stores/resourceStore";

export class ListGate {
  readonly #held = new Map<string, unknown>();

  constructor(
    private readonly resources: Pick<ResourceStore, "read">,
    private readonly shown: () => boolean,
  ) {}

  read(key: ResourceKey): Versioned<Resource> | undefined {
    const id = `key:${resourceKeyId(key)}`;
    if (!this.shown()) return this.#held.get(id) as Versioned<Resource> | undefined;
    const value = this.resources.read(key);
    this.#held.set(id, value);
    return value;
  }

  hold<T>(name: string, value: () => T): T {
    const id = `value:${name}`;
    if (!this.shown() && this.#held.has(id)) return this.#held.get(id) as T;
    const current = value();
    this.#held.set(id, current);
    return current;
  }
}

export const [getListGate, setListGate] = createContext<ListGate>();
