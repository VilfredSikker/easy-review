export const BUTTON = "rounded-md border border-border bg-surface px-2.5 py-1 text-[12.5px] whitespace-nowrap text-fg-2 hover:bg-hover disabled:opacity-50";
export const BUTTON_ON = "rounded-md border border-accent bg-accent px-2.5 py-1 text-[12.5px] font-semibold whitespace-nowrap text-on-accent";
export const LINK = "self-start text-[12px] text-fg-3 underline decoration-border underline-offset-2 hover:text-fg";
export const ROW = "flex w-full items-baseline gap-2 rounded px-1.5 py-[3px] text-left text-[12.5px] text-fg-2 hover:bg-hover";
const HEADING_BASE = "m-0 mb-1 text-[12.5px] font-semibold";
export const HEADING = `${HEADING_BASE} text-fg-2`;
export const TONE_HEADING = {
  error: `${HEADING_BASE} text-error`,
  success: `${HEADING_BASE} text-success`,
  warning: `${HEADING_BASE} text-warning`,
} as const;
export const FINDING_BORDER = { error: "border-error", warning: "border-warning", info: "border-fg-3" } as const;
export const PATHS = "font-mono text-[11.5px] leading-[1.6] text-fg-2";
export const BUTTON_PRIMARY =
  "rounded-md border border-accent bg-accent px-2.5 py-1 text-[12.5px] font-semibold whitespace-nowrap text-on-accent hover:opacity-90 disabled:opacity-50";
