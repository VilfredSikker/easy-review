import { describe, expect, it } from "bun:test";
import { resources } from "$lib/stores/resourceStore";
import { createBackend } from "./backend";

describe("createBackend", () => {
  it("adopts the module's resource store, so the app runs on exactly one", () => {
    const first = createBackend({ resources, log: () => {} });
    const second = createBackend({ resources, log: () => {} });
    expect(first.resources).toBe(resources);
    expect(second.resources).toBe(first.resources);
  });
});
