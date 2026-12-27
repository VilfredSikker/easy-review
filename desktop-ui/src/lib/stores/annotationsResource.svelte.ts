import { AiAsks } from "./aiAsks";
import { AnnotationsAdapter, JOBS, annotationsKey, browserAnnotationsKey } from "./annotationsAdapter";
import { AnnotationWrites } from "./annotationWrites";
import { app } from "./app.svelte";
import { pageView } from "./pageView.svelte";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

export const annotationWrites = new AnnotationWrites({
  store: resources,
  activeKey: () => tabsResource.activeKey,
  shownAi: () => pageView.current?.ai ?? null,
});

export const aiAsks = new AiAsks({ store: resources, activeKey: () => tabsResource.activeKey });

export const annotationsResource = new AnnotationsAdapter({
  store: resources,
  activeKey: () => tabsResource.activeKey,
  paints: () => annotationWrites.paints(),
});

// The page reads the AI fields from the resources: the active tab's
// annotations and browser annotations are shown, and so is `jobs`, whose
// in-flight replies join the threads and findings.
pageView.overlay((raw) => annotationsResource.overlay(raw));
app.routeCmds((command, args) => annotationWrites.route(command, args));
app.routeCmds((command, args) => aiAsks.route(command, args));
$effect.root(() => {
  $effect(() => resources.show(JOBS));
  $effect(() => {
    const key = tabsResource.activeKey;
    if (key === null) return;
    return resources.show(annotationsKey(key));
  });
});

export function holdBrowserAnnotations(): boolean {
  const key = tabsResource.activeKey;
  return key !== null && resources.read(browserAnnotationsKey(key)) !== undefined;
}
