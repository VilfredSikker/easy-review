export interface WelcomeInputs {
  loading: boolean;
  projects: number;
  asked: boolean;
}

export function welcomeFillsWindow(s: WelcomeInputs): boolean {
  return !s.loading && (s.projects === 0 || s.asked);
}
