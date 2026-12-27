import type { Confidence } from "$lib/pageTypes";

export class FindingsVisibilityStore {
  showResolved = $state(false);

  minTrustOverride = $state<Confidence | null>(null);

  toggleResolved() {
    this.showResolved = !this.showResolved;
  }

  setMinTrust(level: Confidence | null) {
    this.minTrustOverride = level;
  }

  minTrust(fallback: Confidence): Confidence {
    return this.minTrustOverride ?? fallback;
  }
}
