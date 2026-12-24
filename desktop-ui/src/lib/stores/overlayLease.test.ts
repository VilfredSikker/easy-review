import { describe, expect, it } from "bun:test";
import { leaseOverlay } from "./overlayLease";

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

function backend() {
  const released: number[] = [];
  let grant: (lease: number) => void = () => {};
  return {
    released,
    grant: (lease: number) => grant(lease),
    acquire: () =>
      new Promise<{ lease: number }>((resolve) => {
        grant = (lease) => resolve({ lease });
      }),
    release: (lease: number) => {
      released.push(lease);
      return Promise.resolve();
    },
  };
}

describe("an overlay lease", () => {
  it("is ready only once the backend has parked the pages", async () => {
    const host = backend();
    let ready = false;
    const lease = leaseOverlay(host.acquire, host.release);
    void lease.ready.then(() => {
      ready = true;
    });
    await settle();
    expect(ready).toBe(false);

    host.grant(4);
    await settle();
    expect(ready).toBe(true);
    lease.release();
    lease.release();
    await settle();
    expect(host.released).toEqual([4]);
  });

  it("released before it was granted, it is returned once granted", async () => {
    const host = backend();
    const lease = leaseOverlay(host.acquire, host.release);
    lease.release();
    await settle();
    expect(host.released).toEqual([]);
    host.grant(9);
    await settle();
    expect(host.released).toEqual([9]);
  });

  it("is ready without a backend, so a modal still opens", async () => {
    const lease = leaseOverlay(
      () => Promise.reject(new Error("no Tauri backend")),
      () => Promise.resolve(),
    );
    await lease.ready;
    lease.release();
  });
});
