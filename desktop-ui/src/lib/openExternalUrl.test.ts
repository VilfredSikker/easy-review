import { afterEach, describe, expect, it, mock } from "bun:test";

let inTauri = false;
const invoked: string[] = [];
const tauriCore = await import("@tauri-apps/api/core");
mock.module("@tauri-apps/api/core", () => ({
  ...tauriCore,
  isTauri: () => inTauri,
  invoke: (command: string) => {
    invoked.push(command);
    return Promise.reject(new Error("no browser to open it with"));
  },
}));

const { isExternalHttpUrl, openExternalUrl } = await import("./openExternalUrl");

describe("openExternalUrl", () => {
  const opened: string[] = [];
  const saved = Reflect.get(globalThis, "window");

  afterEach(() => {
    Object.assign(globalThis, { window: saved });
    opened.length = 0;
    invoked.length = 0;
  });

  function stubWindow() {
    Object.assign(globalThis, { window: { open: (url: string) => opened.push(url) } });
  }

  it("reports a failed open in the app instead of retrying it through the webview", async () => {
    inTauri = true;
    stubWindow();
    const reports: string[] = [];
    await openExternalUrl("https://ledger.test/pr/1", async (message) => {
      reports.push(message);
    });
    expect(invoked).toEqual(["open_url_in_browser"]);
    expect(opened).toEqual([]);
    expect(reports).toEqual(["Could not open the link: no browser to open it with"]);
  });

  it("opens a new tab outside the app", async () => {
    inTauri = false;
    stubWindow();
    await openExternalUrl(" https://ledger.test/pr/1 ");
    expect(invoked).toEqual([]);
    expect(opened).toEqual(["https://ledger.test/pr/1"]);
  });
});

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
