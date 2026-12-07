import { profileLog, profileRequested } from "$lib/profileLog";

export type ViewState = { view: string; mode: string };

export type ViewSwitch = {
  from_view: string;
  to_view: string;
  from_mode: string;
  to_mode: string;
  changed_at: number;
  input_at: number | null;
};

export const INPUT_MAX_AGE_MS = 5000;

export class ViewSwitchTracker {
  private last: ViewState | null = null;
  private lastInputAt: number | null = null;

  noteInput(at: number): void {
    this.lastInputAt = at;
  }

  observe(next: ViewState, at: number): ViewSwitch | null {
    const prev = this.last;
    this.last = { ...next };
    if (!prev || (prev.view === next.view && prev.mode === next.mode)) return null;
    const input = this.lastInputAt;
    this.lastInputAt = null;
    return {
      from_view: prev.view,
      to_view: next.view,
      from_mode: prev.mode,
      to_mode: next.mode,
      changed_at: at,
      input_at: input !== null && at - input <= INPUT_MAX_AGE_MS ? input : null,
    };
  }
}

export function viewSwitchFields(
  change: ViewSwitch,
  paintedAt: number,
): Record<string, string | number | boolean> {
  return {
    from_view: change.from_view,
    to_view: change.to_view,
    from_mode: change.from_mode,
    to_mode: change.to_mode,
    change_to_paint_ms: Math.round(paintedAt - change.changed_at),
    input_to_paint_ms: change.input_at === null ? -1 : Math.round(paintedAt - change.input_at),
  };
}

function afterNextPaint(run: () => void): void {
  requestAnimationFrame(() => requestAnimationFrame(run));
}

export function createViewSwitchProfiler(): {
  start: () => () => void;
  observe: (next: ViewState) => void;
} {
  const tracker = new ViewSwitchTracker();
  const noteInput = () => tracker.noteInput(performance.now());
  return {
    start: () => {
      if (!profileRequested()) return () => {};
      window.addEventListener("pointerdown", noteInput, { capture: true, passive: true });
      window.addEventListener("keydown", noteInput, { capture: true, passive: true });
      return () => {
        window.removeEventListener("pointerdown", noteInput, { capture: true });
        window.removeEventListener("keydown", noteInput, { capture: true });
      };
    },
    observe: (next) => {
      const change = tracker.observe(next, performance.now());
      if (!change || !profileRequested()) return;
      afterNextPaint(() => profileLog("view_switch_painted", viewSwitchFields(change, performance.now())));
    },
  };
}

export function logMount(kind: string, startedAt: number, fields: Record<string, string | number | boolean> = {}): void {
  if (!profileRequested()) return;
  profileLog(kind, { ...fields, mount_ms: Math.round(performance.now() - startedAt) });
}
