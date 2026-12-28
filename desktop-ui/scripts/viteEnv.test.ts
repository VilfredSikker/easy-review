import { describe, expect, it } from "bun:test";
import { shared } from "../vite.base";

describe("vite envPrefix", () => {
  it("keeps the updater signing secrets out of the client bundle", () => {
    const prefixes = [shared.envPrefix].flat();
    for (const secret of ["TAURI_SIGNING_PRIVATE_KEY", "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"]) {
      expect(prefixes.some((prefix) => secret.startsWith(prefix))).toBe(false);
    }
    expect(prefixes.some((prefix) => "TAURI_ENV_PLATFORM".startsWith(prefix))).toBe(true);
  });
});
