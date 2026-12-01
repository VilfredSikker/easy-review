import type { ChecklistItemSnapshot } from "./types";

export const CHECKLIST_CATEGORY_ORDER: readonly string[] = [
  "schema",
  "tests",
  "api",
  "auth",
  "plan",
];

const CATEGORY_LABELS: Record<string, string> = {
  schema: "Schema",
  tests: "Tests",
  api: "API",
  auth: "Auth",
  plan: "Plan",
};

export interface ChecklistGroup {
  category: string;
  label: string;
  rows: { index: number; item: ChecklistItemSnapshot }[];
}

export function groupChecklistItems(items: ChecklistItemSnapshot[]): ChecklistGroup[] {
  const byCategory = new Map<string, ChecklistGroup>();
  items.forEach((item, index) => {
    const category = item.category.trim();
    let group = byCategory.get(category);
    if (!group) {
      group = { category, label: checklistCategoryLabel(category), rows: [] };
      byCategory.set(category, group);
    }
    group.rows.push({ index, item });
  });

  const rank = (category: string): number => {
    const known = CHECKLIST_CATEGORY_ORDER.indexOf(category);
    return known === -1 ? CHECKLIST_CATEGORY_ORDER.length : known;
  };
  return [...byCategory.values()].sort((a, b) => rank(a.category) - rank(b.category));
}

export function checklistCategoryLabel(category: string): string {
  if (!category) return "Other";
  return CATEGORY_LABELS[category] ?? category;
}

export function checklistProgress(items: ChecklistItemSnapshot[]): string {
  return `${items.filter((i) => i.checked).length}/${items.length}`;
}
