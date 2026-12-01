export const CODE_FILTER = "kind:code";

export function nextCodeFilter(current: string | null | undefined): string | null {
  return current?.trim() === CODE_FILTER ? null : CODE_FILTER;
}
