import { AnnotationStrip } from "$lib/annotationStrip";
import { SELECTION_CLEARED } from "$lib/browserMarkers";
import { browser, pageKey } from "./browser.svelte";
import { browserFocusShell, browserSendToPage } from "./browserHost";
import { resources } from "./resourceStore";

export const annotationStrip = new AnnotationStrip({
  send: (command) => resources.send(command),
  whenAt: (key, version) => resources.whenAt(key, version),
  painted: (tab) => {
    const held = resources.get({ kind: "annotations", tab })?.value;
    return held?.kind === "annotations" ? held.view : null;
  },
  page: () => pageKey(browser.url),
  focusShell: browserFocusShell,
  clearSelection: (tab) => {
    browserSendToPage(SELECTION_CLEARED, tab).catch(() => {});
  },
  exitAnnotate: (tab) => {
    void browser.setAnnotateMode(false, tab);
  },
});
