import { describe, expect, it } from "bun:test";

const { isExternalHttpUrl } = await import("./openExternalUrl");

describe("isExternalHttpUrl", () => {
  it("accepts absolute http and https URLs", () => {
    expect(isExternalHttpUrl("https://example.com/a")).toBe(true);
    expect(isExternalHttpUrl("http://localhost:3000/")).toBe(true);
  });

  it("refuses in-app hrefs that only resolve to http against the dev server", () => {
    const saved = Reflect.get(globalThis, "window");
    Object.assign(globalThis, { window: { location: { href: "http://localhost:5183/#" } } });
    try {
      for (const href of ["#", "#section", "/settings", "src/app.ts", "?q=1"]) {
        expect(isExternalHttpUrl(href)).toBe(false);
      }
    } finally {
      Object.assign(globalThis, { window: saved });
    }
  });

  it("refuses other schemes and empty values", () => {
    for (const href of ["mailto:a@example.com", "javascript:void(0)", "tauri://localhost/", "", null, undefined]) {
      expect(isExternalHttpUrl(href)).toBe(false);
    }
  });
});
