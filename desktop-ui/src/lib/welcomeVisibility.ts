import type { MainViewMode } from "$lib/stores/app.svelte";

export interface WelcomeInputs {
  naturalEmpty: boolean;
  explicitFullWelcome: boolean;
  loading: boolean;
  mainView: MainViewMode;
}

export function showFullWelcome(s: WelcomeInputs): boolean {
  return (s.naturalEmpty || s.explicitFullWelcome) && !s.loading && s.mainView !== "settings";
}
