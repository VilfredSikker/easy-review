import { describe, expect, it } from "bun:test";
import { failureFor, paneOutcome, paneStep, popupNoticeKey } from "./browserPane";
import { NO_NAV } from "$lib/stores/browserView";

describe("paneStep", () => {
  it("hides whenever the pane is not visible", () => {
    expect(paneStep(false, 1, 1, "http://localhost:5173/")).toBe("hide");
    expect(paneStep(false, null, null, "")).toBe("hide");
  });

  it("opens the active tab's page once per tab", () => {
    expect(paneStep(true, 1, null, "http://localhost:5173/")).toBe("open");
    expect(paneStep(true, 1, 1, "http://localhost:5173/")).toBe("none");
  });

  it("opens the new tab's own page after a switch with the pane still shown", () => {
    expect(paneStep(true, 2, 1, "http://localhost:3000/")).toBe("open");
  });

  it("reopens after a modal cleared the opened tab", () => {
    expect(paneStep(false, 1, 1, "http://localhost:5173/")).toBe("hide");
    expect(paneStep(true, 1, null, "http://localhost:5173/")).toBe("open");
  });

  it("has nothing to open without a tab or a page", () => {
    expect(paneStep(true, null, null, "http://localhost:5173/")).toBe("none");
    expect(paneStep(true, 1, null, "  ")).toBe("blank");
    expect(paneStep(true, 1, null, "about:blank")).toBe("blank");
  });
});

describe("paneOutcome", () => {
  it("drops a closed tab, toasts a bad address and shows any other error as a failure", () => {
    expect(paneOutcome({ kind: "not_found", message: "gone" }, 1, "u", false)).toEqual({ kind: "gone" });
    expect(paneOutcome({ kind: "invalid", message: "bad" }, 1, "u", true)).toEqual({
      kind: "invalid",
      message: "bad",
    });
    expect(paneOutcome({ kind: "internal", message: "no webview" }, 1, "u", true)).toEqual({
      kind: "failed",
      failure: { tab: 1, url: "u", navigate: true, message: "no webview" },
    });
    expect(paneOutcome(new Error("boom"), 2, "v", false)).toEqual({
      kind: "failed",
      failure: { tab: 2, url: "v", navigate: false, message: "boom" },
    });
  });
});

describe("failureFor", () => {
  it("shows a failure only on the tab it happened in", () => {
    const failure = { tab: 1, url: "u", navigate: false, message: "m" };
    expect(failureFor(failure, 1)).toBe(failure);
    expect(failureFor(failure, 2)).toBeNull();
    expect(failureFor(null, 1)).toBeNull();
  });
});

describe("popupNoticeKey", () => {
  const opened = { ...NO_NAV, navigation: 2, opened_externally: "https://example.com/" };

  it("names a popup the tab opened outside, and nothing when there is none", () => {
    expect(popupNoticeKey(12, true, opened)).toBe("12|0|2|https://example.com/");
    expect(popupNoticeKey(12, true, NO_NAV)).toBeNull();
    expect(popupNoticeKey(null, true, opened)).toBeNull();
    expect(popupNoticeKey(12, false, opened)).toBeNull();
  });

  it("changes on the next navigation, so a dismissed notice does not come back for a new one", () => {
    const next = { ...opened, navigation: 3 };
    expect(popupNoticeKey(12, true, next)).not.toBe(popupNoticeKey(12, true, opened));
    expect(popupNoticeKey(11, true, opened)).not.toBe(popupNoticeKey(12, true, opened));
  });
});
