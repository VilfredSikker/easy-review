import { AnnotationStrip, shouldTakeFocus, storedByClient } from "$lib/annotationStrip";
import { SELECTION_CLEARED } from "$lib/browserMarkers";
import { browser } from "./browser.svelte";
import { browserFocusShell, browserSendToPage } from "./browserHost";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

export const annotationStrip = new AnnotationStrip({
  send: (command) => resources.send(command),
  whenAt: (key, version) => resources.whenAt(key, version),
  painted: (tab) => {
    const held = resources.get({ kind: "annotations", tab })?.value;
    return held?.kind === "annotations" ? held.view : null;
  },
  stored: (tab, id) => storedByClient(resources.get({ kind: "browser_annotations", tab })?.value, id),
  mayTakeFocus: () => shouldTakeFocus(document.hasFocus(), document.activeElement),
  focusShell: browserFocusShell,
  clearSelection: (tab) => {
    browserSendToPage(SELECTION_CLEARED, tab).catch(() => {});
  },
  exitAnnotate: (tab) => {
    void browser.setAnnotateMode(false, tab);
  },
  afterLayout: () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))),
});

$effect.root(() => {
  $effect(() => {
    if (tabsResource.loaded) annotationStrip.retain(tabsResource.keys);
  });
});
