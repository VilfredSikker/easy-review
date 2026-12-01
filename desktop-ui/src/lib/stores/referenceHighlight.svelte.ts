
import {
  identifierClickAction,
  smartCaseSensitive,
  type IdentifierClickAction,
  type MatchOptions,
} from "$lib/referenceHighlight";

export type HighlightMode = "identifier" | "query";

class ReferenceHighlight {
  identifier = $state<string | null>(null);
  mode = $state<HighlightMode>("identifier");
  popoverOpen = $state(false);
  popoverAnchor = $state<{ x: number; y: number } | null>(null);
  searchOpen = $state(false);
  searchActiveIdx = $state(-1);
  searchFocusEpoch = $state(0);

  get matchOptions(): MatchOptions {
    if (this.mode === "query") {
      return {
        wordBoundary: false,
        caseSensitive: smartCaseSensitive(this.identifier ?? ""),
      };
    }
    return { wordBoundary: true, caseSensitive: true };
  }

  toggle(ident: string | null): void {
    this.applyClick(identifierClickAction(ident, { cmd: false, searchOpen: this.searchOpen }), null);
  }

  openUsages(ident: string | null, anchor: { x: number; y: number }): void {
    this.applyClick(identifierClickAction(ident, { cmd: true, searchOpen: this.searchOpen }), anchor);
  }

  private applyClick(
    action: IdentifierClickAction,
    anchor: { x: number; y: number } | null,
  ): void {
    switch (action.kind) {
      case "noop":
        return;
      case "clear":
        this.clear();
        return;
      case "set-query":
        this.setQuery(action.ident);
        return;
      case "toggle":
        this.identifier = action.ident !== this.identifier ? action.ident : null;
        this.mode = "identifier";
        this.searchActiveIdx = -1;
        this.popoverOpen = false;
        this.popoverAnchor = null;
        return;
      case "open-popover":
        this.identifier = action.ident;
        this.mode = "identifier";
        this.searchActiveIdx = -1;
        this.popoverAnchor = anchor;
        this.popoverOpen = true;
        
    }
  }

  setQuery(q: string): void {
    this.identifier = q.length > 0 ? q : null;
    this.mode = "query";
    this.searchActiveIdx = -1;
    this.popoverOpen = false;
    this.popoverAnchor = null;
  }

  openSearch(prefill: string | null = null): void {
    this.searchOpen = true;
    this.searchFocusEpoch += 1;
    this.popoverOpen = false;
    this.popoverAnchor = null;
    if (prefill !== null && prefill.length > 0) {
      this.identifier = prefill;
      this.mode = "query";
      this.searchActiveIdx = -1;
    } else if (this.identifier !== null) {
      this.mode = "query";
      this.searchActiveIdx = -1;
    }
  }

  closeSearch(): void {
    this.searchOpen = false;
    this.clear();
  }

  closePopover(): void {
    this.popoverOpen = false;
  }

  clear(): void {
    this.identifier = null;
    this.mode = "identifier";
    this.searchActiveIdx = -1;
    this.popoverOpen = false;
    this.popoverAnchor = null;
  }

  get active(): boolean {
    return this.identifier !== null;
  }
}

export const refHighlight = new ReferenceHighlight();
