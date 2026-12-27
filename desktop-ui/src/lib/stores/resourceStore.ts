import { SvelteMap, createSubscriber } from "svelte/reactivity";
import { resourceClient, type ResourceClient } from "$lib/protocol/client";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { ErError } from "$lib/protocol/generated/ErError";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceChanged } from "$lib/protocol/generated/ResourceChanged";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";

/**
 * How often the store asks for the versions of what it shows when no push
 * came. A missed push is the backend's bug to fix; this only bounds how long
 * one can leave the page stale (ADR 0072).
 */
export const SAFETY_NET_MS = 30_000;

export const LINGER_MS = 30_000;

/** One string per key, so keys that are equal as values share an entry. */
export function resourceKeyId(key: ResourceKey): string {
  const entries = Object.entries(key).sort(([a], [b]) => a.localeCompare(b));
  return JSON.stringify(entries);
}

interface Shown {
  key: ResourceKey;
  holders: number;
}

/**
 * The resources the page shows, each at the version it was fetched.
 *
 * A key is fetched when it is first shown, and again only when a push, an
 * `Ack` or a version check names a version above the one held. The version
 * check runs once the push listener is attached, since a push sent before
 * that is lost, and then on the safety net.
 */
export class ResourceStore {
  private readonly values = new SvelteMap<string, Versioned<Resource>>();
  private readonly shown = new Map<string, Shown>();
  private readonly held = new Map<string, number>();
  private readonly inFlight = new Set<string>();
  private readonly announced = new Map<string, number>();
  private readonly waiters = new Map<string, { version: number; resolve: () => void }[]>();
  private readonly lingering = new Map<string, ReturnType<typeof setTimeout>>();
  private readonly rechecks = new Map<string, Promise<number>>();
  private readonly subscribers = new Map<string, () => void>();
  private readonly listeners = new Map<string, Set<(entry: Versioned<Resource>) => void>>();
  private unlisten: (() => void) | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private running = false;

  constructor(
    private readonly client: ResourceClient,
    private readonly safetyNetMs = SAFETY_NET_MS,
    private readonly report: (e: ErError) => void = (e) =>
      console.warn(`[resources] ${e.kind}: ${e.message}`),
    private readonly lingerMs = LINGER_MS,
  ) {}

  get(key: ResourceKey): Versioned<Resource> | undefined {
    return this.values.get(resourceKeyId(key));
  }

  read(key: ResourceKey): Versioned<Resource> | undefined {
    const id = resourceKeyId(key);
    let subscribe = this.subscribers.get(id);
    if (!subscribe) {
      subscribe = createSubscriber(() => this.show(key));
      this.subscribers.set(id, subscribe);
    }
    subscribe();
    if (!this.shown.has(id) && !this.lingering.has(id)) this.subscribers.delete(id);
    return this.values.get(id);
  }

  async load(key: ResourceKey): Promise<Resource | undefined> {
    const id = resourceKeyId(key);
    const release = this.show(key);
    try {
      const rechecked = (await this.rechecks.get(id)) ?? 0;
      await this.whenAt(key, Math.max(rechecked, this.announced.get(id) ?? 0));
      return this.values.get(id)?.value;
    } finally {
      release();
    }
  }

  onAccept(key: ResourceKey, listener: (entry: Versioned<Resource>) => void): () => void {
    const id = resourceKeyId(key);
    const listeners = this.listeners.get(id) ?? new Set();
    listeners.add(listener);
    this.listeners.set(id, listeners);
    return () => {
      listeners.delete(listener);
      if (listeners.size === 0 && this.listeners.get(id) === listeners) this.listeners.delete(id);
    };
  }

  show(key: ResourceKey): () => void {
    const id = resourceKeyId(key);
    const entry = this.shown.get(id);
    if (entry) {
      entry.holders += 1;
    } else {
      this.shown.set(id, { key, holders: 1 });
      if (this.lingering.has(id)) this.reshow(key, id);
      else void this.refetch([key]);
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.release(id);
    };
  }

  async start(): Promise<void> {
    if (this.running) return;
    this.running = true;
    const unlisten = await this.client.onChanged((changed) => void this.applyChanges(changed));
    if (!this.running) {
      unlisten();
      return;
    }
    this.unlisten = unlisten;
    await this.checkVersions();
    this.arm();
  }

  stop(): void {
    this.running = false;
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    this.unlisten?.();
    this.unlisten = null;
    for (const [id, timer] of this.lingering) {
      clearTimeout(timer);
      this.forget(id);
    }
  }

  /**
   * Resolves once the key is held at `version` or above, so a caller that
   * sent a command can read what it wrote. Also resolves when the key is
   * released or a fetch of it fails, so nothing waits on a key no one shows.
   */
  whenAt(key: ResourceKey, version: number): Promise<void> {
    const id = resourceKeyId(key);
    const held = this.held.get(id);
    if (!this.shown.has(id) || (held !== undefined && held >= version)) return Promise.resolve();
    return new Promise((resolve) => {
      const waiting = this.waiters.get(id) ?? [];
      waiting.push({ version, resolve });
      this.waiters.set(id, waiting);
    });
  }

  async send(command: Command): Promise<Ack> {
    const ack = await this.client.send(command);
    void this.applyChanges(ack.changed);
    return ack;
  }

  recheck(keys: readonly ResourceKey[]): void {
    void this.checkVersions(keys);
  }

  applyChanges(changed: readonly ResourceChanged[]): Promise<void> {
    const due: ResourceKey[] = [];
    for (const { key, version } of changed) {
      const id = resourceKeyId(key);
      if (!this.shown.has(id)) continue;
      if (this.inFlight.has(id)) {
        this.announced.set(id, Math.max(version, this.announced.get(id) ?? version));
        continue;
      }
      const held = this.held.get(id);
      if (held === undefined || version > held) due.push(key);
    }
    return this.refetch(due);
  }

  private release(id: string): void {
    const entry = this.shown.get(id);
    if (!entry) return;
    entry.holders -= 1;
    if (entry.holders > 0) return;
    this.shown.delete(id);
    this.announced.delete(id);
    this.wake(id, Number.POSITIVE_INFINITY);
    this.lingering.set(id, setTimeout(() => this.forget(id), this.lingerMs));
  }

  private reshow(key: ResourceKey, id: string): void {
    clearTimeout(this.lingering.get(id));
    this.lingering.delete(id);
    const check = this.recheckOne(key);
    this.rechecks.set(id, check);
    void check.finally(() => {
      if (this.rechecks.get(id) === check) this.rechecks.delete(id);
    });
  }

  private forget(id: string): void {
    this.lingering.delete(id);
    if (this.shown.has(id)) return;
    this.held.delete(id);
    this.values.delete(id);
    this.subscribers.delete(id);
  }

  private async recheckOne(key: ResourceKey): Promise<number> {
    try {
      const [version] = await this.client.versions([key]);
      await this.applyChanges([{ key, version }]);
      return version;
    } catch (e) {
      this.report(e as ErError);
      return 0;
    }
  }

  private wake(id: string, version: number): void {
    const waiting = this.waiters.get(id);
    if (!waiting) return;
    const left = waiting.filter((w) => w.version > version);
    for (const w of waiting) if (w.version <= version) w.resolve();
    if (left.length > 0) this.waiters.set(id, left);
    else this.waiters.delete(id);
  }

  private arm(): void {
    this.timer = setTimeout(() => {
      void this.checkVersions().then(() => {
        if (this.running) this.arm();
      });
    }, this.safetyNetMs);
  }

  private async checkVersions(
    keys: readonly ResourceKey[] = [...this.shown.values()].map((entry) => entry.key),
  ): Promise<void> {
    if (keys.length === 0) return;
    try {
      const versions = await this.client.versions([...keys]);
      await this.applyChanges(keys.map((key, i) => ({ key, version: versions[i] })));
    } catch (e) {
      this.report(e as ErError);
    }
  }

  private async refetch(keys: readonly ResourceKey[]): Promise<void> {
    const asked = keys.filter((key) => !this.inFlight.has(resourceKeyId(key)));
    if (asked.length === 0) return;
    for (const key of asked) this.inFlight.add(resourceKeyId(key));
    try {
      for (const entry of await this.client.fetch([...asked])) this.accept(entry);
    } catch (e) {
      this.report(e as ErError);
      for (const key of asked) this.wake(resourceKeyId(key), Number.POSITIVE_INFINITY);
    } finally {
      this.settle(asked);
    }
  }

  private accept(entry: Versioned<Resource>): void {
    const id = resourceKeyId(entry.key);
    if (!this.shown.has(id)) return;
    const held = this.held.get(id);
    // Replies can land out of order; an older one never replaces a newer one.
    if (held !== undefined && entry.version <= held) return;
    this.held.set(id, entry.version);
    this.values.set(id, entry);
    this.wake(id, entry.version);
    for (const listener of this.listeners.get(id) ?? []) {
      try {
        listener(entry);
      } catch (e) {
        this.report({ kind: "internal", message: `onAccept listener failed: ${String(e)}` });
      }
    }
  }

  private settle(asked: readonly ResourceKey[]): void {
    const again: ResourceChanged[] = [];
    for (const key of asked) {
      const id = resourceKeyId(key);
      this.inFlight.delete(id);
      const version = this.announced.get(id);
      this.announced.delete(id);
      if (version !== undefined) again.push({ key, version });
    }
    if (again.length > 0) void this.applyChanges(again);
  }
}

export const resources = new ResourceStore(resourceClient());
