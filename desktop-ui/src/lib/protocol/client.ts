import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Ack } from "./generated/Ack";
import type { Command } from "./generated/Command";
import type { ErError } from "./generated/ErError";
import type { ErErrorKind } from "./generated/ErErrorKind";
import type { Resource } from "./generated/Resource";
import type { ResourceChanged } from "./generated/ResourceChanged";
import type { ResourceKey } from "./generated/ResourceKey";
import type { ResourceVersion } from "./generated/ResourceVersion";
import type { Versioned } from "./generated/Versioned";

export const RESOURCES_EVENT = "er://resources";

export type Invoke = <T>(command: string, args: Record<string, unknown>) => Promise<T>;

export type ListenResources = (
  event: string,
  handler: (event: { payload: ResourceChanged[] }) => void,
) => Promise<() => void>;

export interface ResourceClient {
  send(command: Command): Promise<Ack>;
  fetch(keys: ResourceKey[]): Promise<Versioned<Resource>[]>;
  versions(keys: ResourceKey[]): Promise<ResourceVersion[]>;
  onChanged(handler: (changed: ResourceChanged[]) => void): Promise<() => void>;
}

const ERROR_KINDS: readonly ErErrorKind[] = [
  "not_found",
  "moved",
  "stale",
  "refused",
  "cost_limit",
  "timeout",
  "disconnected",
  "github",
  "invalid",
  "unsupported",
  "internal",
];

export function asErError(e: unknown): ErError {
  if (typeof e === "object" && e !== null) {
    const { kind, message } = e as Partial<ErError>;
    if (typeof kind === "string" && ERROR_KINDS.includes(kind) && typeof message === "string") {
      return { kind, message };
    }
  }
  return { kind: "internal", message: e instanceof Error ? e.message : String(e) };
}

export function isNotFound(e: unknown): boolean {
  return asErError(e).kind === "not_found";
}

export function isInvalid(e: unknown): boolean {
  return asErError(e).kind === "invalid";
}

async function call<T>(run: Invoke, command: string, args: Record<string, unknown>): Promise<T> {
  try {
    return await run<T>(command, args);
  } catch (e) {
    throw asErError(e);
  }
}

export function resourceClient(
  run: Invoke = invoke,
  listenTo: ListenResources = listen<ResourceChanged[]>,
): ResourceClient {
  return {
    send: (command) => call<Ack>(run, "er_send", { command }),
    fetch: (keys) => call<Versioned<Resource>[]>(run, "er_fetch", { keys }),
    versions: (keys) => call<ResourceVersion[]>(run, "er_versions", { keys }),
    onChanged: (handler) => listenTo(RESOURCES_EVENT, (event) => handler(event.payload)),
  };
}
