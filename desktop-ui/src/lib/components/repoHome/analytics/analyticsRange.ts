export const RANGES = ["7", "30", "90"] as const;

export type Range = (typeof RANGES)[number];

export function rangeOf(param: string | null): Range {
  return RANGES.find((range) => range === param) ?? "30";
}
