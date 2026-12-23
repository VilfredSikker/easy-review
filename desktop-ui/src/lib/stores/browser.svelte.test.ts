import { describe, expect, it } from "bun:test";
import {
  BLANK_BROWSER_URL,
  defaultDevUrl,
  fromProxyUrl,
  annotationMatchesPage,
  pageKey,
  urlPath,
  DEFAULT_DEV_URL,
} from "./browserUrl";

describe("defaultDevUrl", () => {
  it("falls back to the vite dev port when nothing is known", async () => {
    expect(await defaultDevUrl()).toBe(DEFAULT_DEV_URL);
    // No Tauri runtime in unit tests — `invoke` rejects, so we fall back.
    expect(await defaultDevUrl("/tmp/some-repo")).toBe(DEFAULT_DEV_URL);
  });

  it("returns a localhost URL", async () => {
    expect(await defaultDevUrl()).toMatch(/^http:\/\/localhost:\d+$/);
  });
});

describe("urlPath", () => {
  it("strips query and hash from a full URL", () => {
    expect(urlPath("http://localhost:5173/dashboard?x=1#frag")).toBe("/dashboard");
  });

  it("returns '/' for a bare origin", () => {
    expect(urlPath("http://localhost:5173")).toBe("/");
  });

  it("preserves a path-only input", () => {
    expect(urlPath("/foo/bar")).toBe("/foo/bar");
  });

  it("strips query from a path-only input", () => {
    expect(urlPath("/foo?bar=1")).toBe("/foo");
  });
});

describe("fromProxyUrl", () => {
  it("reads the proxy URLs older annotations were saved under", () => {
    expect(fromProxyUrl("erps://google.com/search?q=x")).toBe("https://google.com/search?q=x");
    expect(fromProxyUrl("erp://localhost:6006/iframe.html")).toBe("http://localhost:6006/iframe.html");
    expect(fromProxyUrl(BLANK_BROWSER_URL)).toBe(BLANK_BROWSER_URL);
  });
});

describe("pageKey / annotationMatchesPage", () => {
  it("uses origin and path while ignoring query and hash", () => {
    expect(pageKey("http://LOCALHOST:5173/dashboard?x=1#frag")).toBe(
      "http://localhost:5173/dashboard",
    );
  });

  it("keeps identical paths on different origins separate", () => {
    expect(pageKey("http://localhost:5173/dashboard")).not.toBe(
      pageKey("https://app.example.com/dashboard"),
    );
  });

  it("matches legacy path-only annotations for the current page", () => {
    expect(annotationMatchesPage("/dashboard", "http://localhost:5173/dashboard?x=1")).toBe(true);
  });

  it("matches annotations saved under a proxy URL", () => {
    expect(annotationMatchesPage("erp://localhost:6006/a", "http://localhost:6006/a?x=1")).toBe(true);
    expect(annotationMatchesPage("erps://google.com/search", "https://google.com/search")).toBe(true);
    expect(annotationMatchesPage("erp://localhost:6006/a", "https://localhost:6006/a")).toBe(false);
  });

  it("includes hash-router paths in page keys", () => {
    expect(pageKey("http://localhost:5173/#/dashboard")).toBe(
      "http://localhost:5173//dashboard",
    );
    expect(pageKey("http://localhost:5173/#/a")).not.toBe(pageKey("http://localhost:5173/#/b"));
  });

  it("keeps pathname-only pages without hash routes separate", () => {
    expect(pageKey("http://localhost:5173/app")).toBe("http://localhost:5173/app");
    expect(pageKey("http://localhost:5173/app#/x")).toBe("http://localhost:5173/app/x");
  });
});
