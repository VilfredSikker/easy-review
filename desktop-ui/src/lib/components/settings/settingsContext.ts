import { getContext, setContext } from "svelte";

const QUERY_KEY = Symbol("settings-query");
const SECTION_KEY = Symbol("settings-section-search");

export function provideSettingsQuery(get: () => string): void {
  setContext(QUERY_KEY, get);
}

export function useSettingsQuery(): () => string {
  return getContext<(() => string) | undefined>(QUERY_KEY) ?? (() => "");
}

export interface SectionSearch {
  showAll: () => boolean;
  report: (row: symbol, matched: boolean) => void;
  drop: (row: symbol) => void;
}

export function provideSectionSearch(search: SectionSearch): void {
  setContext(SECTION_KEY, search);
}

export function useSectionSearch(): SectionSearch | undefined {
  return getContext<SectionSearch | undefined>(SECTION_KEY);
}
