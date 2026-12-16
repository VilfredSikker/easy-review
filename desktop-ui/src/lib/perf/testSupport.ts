import { refreshProfileSwitch } from "$lib/profileLog";
import { resetPerfState } from "./recorder";

const realStorage = globalThis.localStorage;

export function restoreProfileSwitch(): void {
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: realStorage });
  refreshProfileSwitch();
  resetPerfState();
}

export function useProfileSwitch(value: string | null): { reads: () => number } {
  let reads = 0;
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: () => {
        reads += 1;
        return value;
      },
      setItem: () => {},
    },
  });
  refreshProfileSwitch();
  resetPerfState();
  return { reads: () => reads };
}

type Listener = (e: { type: string; timeStamp: number }) => void;

export class FakeTarget {
  readonly listeners = new Map<string, Listener>();

  addEventListener(type: string, fn: Listener): void {
    this.listeners.set(type, fn);
  }

  removeEventListener(type: string): void {
    this.listeners.delete(type);
  }

  fire(type: string, timeStamp: number): void {
    this.listeners.get(type)?.({ type, timeStamp });
  }
}

export class FakeFrames {
  private cb: ((t: number) => void) | null = null;
  scheduled = 0;
  cancelled = 0;

  raf = (cb: (t: number) => void): number => {
    this.cb = cb;
    this.scheduled += 1;
    return this.scheduled;
  };

  cancelRaf = (): void => {
    this.cancelled += 1;
    this.cb = null;
  };

  tick(t: number): void {
    const cb = this.cb;
    this.cb = null;
    cb?.(t);
  }
}
